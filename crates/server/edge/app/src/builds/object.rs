//! The Durable Object that owns the builds of one handle (decision 0281).
//!
//! It is named by the handle, so at most one build of a handle runs at a time. A consumer hands
//! it a delivery (`POST /start`); it keeps the delivery and sets an alarm, and the alarm works
//! the delivery: the control plane builds the site through a [`Streamed`] builder, so every event
//! is in the live log as it happens (`GET /log`) and in the settled log after. The state is the
//! machine's row, written to the object's storage after every change; the ring is memory, so an
//! evicted object tells a reader who was in the middle that the log was cut. An alarm that finds
//! a build silent past its lease or its wall time ends it with a row that says why, and gives its
//! delivery back to the queue.

#![allow(
    clippy::too_many_arguments,
    missing_docs,
    missing_debug_implementations,
    reason = "`durable_object` writes the glue, and the class is a handle the platform owns"
)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use blob_r2::R2;
use build::BuildId;
use build_container::{Container, Host, Limits as ContainerLimits, Settings as ContainerSettings};
use clock::Clock as _;
use control::Worked;
use edge_object_build::{Cancelled, Finished, Next, Outcome, Row, State as Doing, Time};
use edge_worker::{Begin, Building, Log, Platform, Streamed, Taken};
use queue::{Delivery, MessageId};
use serde::{Deserialize, Serialize};
use worker::{Env, Request, Response, Result, State, durable_object};

use super::cloud::Cloud;
use super::unbuilt::Unbuilt;
use super::{Note, Stack};

/// The key of the machine's row in the object's storage.
const ROW: &str = "row";
/// The key of the delivery being worked.
const HELD: &str = "held";

/// The delivery the object holds: what to work, and whether work on it began, so an object that
/// was evicted mid-build leaves the build to its lease and does not start it twice.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Pending {
    begin: Begin,
    worked: bool,
}

/// What a worked delivery says about the machine's build.
struct Verdict;

impl Verdict {
    /// How the build ended, and what a failure said, in the log of the Worker.
    fn of<E: std::error::Error + 'static>(build: BuildId, worked: std::result::Result<Worked, E>) -> Outcome {
        match worked {
            Ok(Worked::Built { .. } | Worked::Previewed { .. }) => Outcome::Succeeded,
            Ok(_) => Outcome::Refused,
            Err(error) => {
                worker::console_error!("build {build}: {error}: {:?}", error.source().map(ToString::to_string));
                Outcome::Failed
            }
        }
    }
}

/// The object of one handle.
#[durable_object]
pub struct BuildObject {
    state: State,
    env: Env,
    building: RefCell<Option<Rc<Building>>>,
    working: Cell<bool>,
}

/// A query parameter of a request, by name.
struct Asked(worker::Url);

impl Asked {
    fn get(&self, name: &str) -> Option<String> {
        self.0.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
    }

    fn build(&self) -> Result<BuildId> {
        let text = self.get("build").ok_or_else(|| worker::Error::RustError("the build is not named".to_owned()))?;
        text.parse().map_err(|source| worker::Error::RustError(format!("the build is not an id: {source}")))
    }
}

impl BuildObject {
    /// The name the builder reaches the blob gateway at: the egress handler answers for it.
    const GATEWAY: &'static str = "blobs.internal";
    /// How much sooner than the machine's wall time the container is stopped, so the adapter
    /// ends the build before the reaper would.
    const MARGIN: std::time::Duration = std::time::Duration::from_secs(30);

    fn time(stack: &Stack) -> Time {
        Time(u64::try_from(stack.clock.now().as_millisecond()).unwrap_or(0))
    }

    /// The machine, restored from the stored row the first time it is asked for.
    async fn building(&self, stack: &Stack) -> Result<Rc<Building>> {
        if let Some(held) = self.building.borrow().clone() {
            return Ok(held);
        }
        let row: Option<Row> = self.state.storage().get(ROW).await?;
        let limits = stack.settings.limits;
        let made = Rc::new(row.map_or_else(|| Building::new(limits), |row| Building::restore(limits, row)));
        Ok(Rc::clone(self.building.borrow_mut().get_or_insert(made)))
    }

    /// Writes the row, and sets the alarm for the next moment something must happen.
    async fn keep(&self, building: &Building, stack: &Stack) -> Result<()> {
        let storage = self.state.storage();
        storage.put(ROW, building.row()).await?;
        if let Some(at) = building.wake() {
            let wait = i64::try_from(at.since(Self::time(stack)).as_millis()).unwrap_or(i64::MAX);
            storage.set_alarm(wait).await?;
        }
        Ok(())
    }

    /// `POST /start`: a delivery for this handle.
    async fn start(&self, mut req: Request, stack: &Stack) -> Result<Response> {
        let begin: Begin = req.json().await?;
        let building = self.building(stack).await?;
        let taken = building.begin(begin, Self::time(stack));
        if matches!(taken, Taken::Accepted { .. }) {
            self.state.storage().put(HELD, Pending { begin, worked: false }).await?;
            self.keep(&building, stack).await?;
            self.state.storage().set_alarm(0_i64).await?;
        } else {
            self.keep(&building, stack).await?;
        }
        Ok(Response::from_json(&taken)?.with_status(202))
    }

    /// `GET /log?build=&from=`: a page of the live log.
    async fn log(&self, asked: &Asked, stack: &Stack) -> Result<Response> {
        let build = asked.build()?;
        // a cursor that is not a number is refused, not read as the start of the log
        let from = match asked.get("from").map(|text| text.parse::<u64>()) {
            None => None,
            Some(Ok(cursor)) => Some(cursor),
            Some(Err(error)) => return Response::error(format!("the cursor `from` is not a number: {error}"), 400),
        };
        let building = self.building(stack).await?;
        match building.read(build, from) {
            Log::Lines { body, next, ended } => {
                let mut response = Response::from_bytes(body)?;
                let headers = response.headers_mut();
                headers.set("content-type", "application/x-ndjson")?;
                headers.set("ink-log-next", &next.to_string())?;
                headers.set("ink-log-ended", if ended { "true" } else { "false" })?;
                Ok(response)
            }
            Log::Cut { asked, oldest } => {
                Ok(Response::from_json(&serde_json::json!({ "cut": { "asked": asked, "oldest": oldest } }))?
                    .with_status(410))
            }
            _ => Response::error("this object holds no live log of the build", 404),
        }
    }

    /// `POST /cancel?build=`: stops the build.
    async fn cancel(&self, asked: &Asked, stack: &Stack) -> Result<Response> {
        let build = asked.build()?;
        let building = self.building(stack).await?;
        let cancelled = building.cancel(build, Self::time(stack));
        self.keep(&building, stack).await?;
        let word = match cancelled {
            Cancelled::Stopped => "stopped",
            Cancelled::Withdrawn => "withdrawn",
            Cancelled::Already(_) => "already",
            _ => "unknown",
        };
        Response::from_json(&serde_json::json!({ "cancel": word }))
    }

    /// `POST /note?build=`: an event the egress handler tells, for the log of the build.
    async fn note(&self, mut req: Request, asked: &Asked, stack: &Stack) -> Result<Response> {
        let build = asked.build()?;
        let note: Note = req.json().await?;
        let event = note.event().map_err(|error| worker::Error::RustError(format!("the note's tag: {error}")))?;
        let building = self.building(stack).await?;
        building.note(build, event, Self::time(stack));
        self.keep(&building, stack).await?;
        Ok(Response::empty()?.with_status(204))
    }

    /// Works `delivery` with the builder that runs in this object's container.
    async fn contained(
        &self,
        delivery: Delivery,
        build: BuildId,
        building: &Rc<Building>,
        stack: &Stack,
    ) -> Result<Outcome> {
        let blobs = R2::new(self.env.bucket("BUCKET")?);
        let wall = stack.settings.limits.wall.saturating_sub(Self::MARGIN);
        let limits = ContainerLimits { wall, ..ContainerLimits::DEFAULT };
        let gateway = Self::GATEWAY.parse::<Host>().map_err(|error| worker::Error::RustError(error.to_string()))?;
        let settings = ContainerSettings { limits, gateway, forges: Vec::new() };
        let adapter = Container::new(Cloud(&self.state), Platform, blobs, settings);
        let builder = Streamed::new(adapter, building, &stack.clock);
        Ok(Verdict::of(build, stack.control.work_delivery(&builder, delivery, stack.clock.now()).await))
    }

    /// Works the held delivery with the control plane, then settles the machine with what came of it.
    async fn work(&self, held: Begin, building: &Rc<Building>, stack: &Stack) -> Result<()> {
        let delivery =
            Delivery { id: MessageId(held.delivery), attempt: held.attempt, body: held.build.to_string().into_bytes() };
        self.state.storage().put(HELD, Pending { begin: held, worked: true }).await?;
        self.working.set(true);
        let outcome = if self.state.container().is_some() {
            self.contained(delivery, held.build, building, stack).await?
        } else {
            let builder = Streamed::new(Unbuilt, building, &stack.clock);
            Verdict::of(held.build, stack.control.work_delivery(&builder, delivery, stack.clock.now()).await)
        };
        self.working.set(false);
        // a build that was reaped or cancelled while it ran is not the machine's any more
        if let Ok(Finished::Failed(Next::Retry { after })) = building.done(held.build, outcome, Self::time(stack)) {
            worker::console_log!("build {} retries in {after:?}", held.build);
        }
        self.state.storage().delete(HELD).await?;
        Ok(())
    }

    /// Gives the delivery of a build found dead back to the queue.
    async fn give_back(&self, held: Begin, stack: &Stack) -> Result<()> {
        let delivery =
            Delivery { id: MessageId(held.delivery), attempt: held.attempt, body: held.build.to_string().into_bytes() };
        stack
            .control
            .give_back(&delivery, stack.clock.now())
            .await
            .map_err(|error| worker::Error::RustError(error.to_string()))?;
        self.state.storage().delete(HELD).await?;
        Ok(())
    }

    /// What an alarm does: end what went silent, else work the delivery that was taken.
    async fn wake(&self, stack: &Stack) -> Result<()> {
        let building = self.building(stack).await?;
        let pending: Option<Pending> = self.state.storage().get(HELD).await?;
        if let Some(reaped) = building.reap(Self::time(stack)) {
            worker::console_error!("build {} was found dead: {:?}", reaped.build, reaped.why);
            if let Some(pending) = pending.filter(|pending| pending.begin.build == reaped.build) {
                self.give_back(pending.begin, stack).await?;
            }
        } else if let Some(pending) = pending {
            let running = matches!(building.state(), Doing::Running(run) if run.build == pending.begin.build);
            if running && !pending.worked && !self.working.get() {
                self.work(pending.begin, &building, stack).await?;
            }
        }
        self.keep(&building, stack).await
    }
}

impl worker::DurableObject for BuildObject {
    fn new(state: State, env: Env) -> Self {
        Self { state, env, building: RefCell::new(None), working: Cell::new(false) }
    }

    async fn fetch(&self, req: Request) -> Result<Response> {
        let stack = Stack::of(&self.env).map_err(worker::Error::from)?;
        let asked = Asked(req.url()?);
        match (req.method(), asked.0.path()) {
            (worker::Method::Post, "/start") => self.start(req, &stack).await,
            (worker::Method::Get, "/log") => self.log(&asked, &stack).await,
            (worker::Method::Post, "/cancel") => self.cancel(&asked, &stack).await,
            (worker::Method::Post, "/note") => self.note(req, &asked, &stack).await,
            (worker::Method::Get, "/row") => {
                let building = self.building(&stack).await?;
                Response::from_json(&building.row())
            }
            _ => Response::error("no such route in the build object", 404),
        }
    }

    async fn alarm(&self) -> Result<Response> {
        let stack = Stack::of(&self.env).map_err(worker::Error::from)?;
        self.wake(&stack).await?;
        Response::ok("")
    }
}
