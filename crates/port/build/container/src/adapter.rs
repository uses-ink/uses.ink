//! The adapter: the Durable Object's side of a hosted build.

use std::pin::pin;
use std::time::Duration;

use blob::{Blob, Chunks};
use build::{Build, Built, Event, Events, Outcome, Relayed, Request, Status, Tag};
use clock::{Clock, Slept};
use futures_util::future::{Either, select};
use model::{Bytes, Hash, Manifest};

use crate::containers::{Body, Containers, Spec};
use crate::error::Error;
use crate::lines::Lines;
use crate::wire::{Done, Frame, Job};
use crate::{Host, Repo};

/// What bounds one container build, each a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// How long the builder may take altogether before the container is stopped.
    pub wall: Duration,
    /// The longest line the builder may write.
    pub line: usize,
    /// How many events the builder may say.
    pub events: usize,
}

impl Limits {
    /// 10 minutes, 1 MiB a line, 100 000 events.
    pub const DEFAULT: Self = Self { wall: Duration::from_mins(10), line: 1 << 20, events: 100_000 };
}

/// What a container build is set up with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The bounds.
    pub limits: Limits,
    /// The name the builder reaches the blob gateway at.
    pub gateway: Host,
    /// The forge hosts that may be reached with the operator's credential: a build reaches the host
    /// of its own repository when it is listed here, and no other.
    pub forges: Vec<Host>,
}

/// The build port over a container.
#[derive(Debug)]
pub struct Container<C, K, B> {
    containers: C,
    clock: K,
    blobs: B,
    settings: Settings,
}

impl<C: Containers, K: Clock, B: Blob> Container<C, K, B> {
    /// An adapter that starts containers with `containers`, bounds them by `clock`, and checks
    /// what they stored in `blobs`: the store the gateway writes to, read directly.
    pub const fn new(containers: C, clock: K, blobs: B, settings: Settings) -> Self {
        Self { containers, clock, blobs, settings }
    }

    fn wall(&self, from: i64) -> Duration {
        let millis = self.clock.now().as_millisecond().saturating_sub(from);
        Duration::from_millis(u64::try_from(millis).unwrap_or(0))
    }

    /// Reads the builder's answer to its end, relaying events, within the wall time.
    async fn listen(&self, mut answer: C::Body, events: &mut impl Events) -> Result<Done, Error<C::Error, B::Error>> {
        let limits = self.settings.limits;
        let mut deadline = pin!(self.clock.sleep(limits.wall));
        let mut lines = Lines::new(limits.line);
        let mut said = 0_usize;
        loop {
            let next = pin!(answer.chunk());
            let chunk = match select(next, deadline.as_mut()).await {
                Either::Left((chunk, _)) => chunk.map_err(Error::Read)?,
                Either::Right((Slept::Elapsed, _)) => return Err(Error::TimedOut { wall: limits.wall }),
                Either::Right((_, pending)) => pending.await.map_err(Error::Read)?,
            };
            let Some(chunk) = chunk else { return Err(Error::Cut { held: lines.rest().len() }) };
            for line in lines.push(&chunk).map_err(Error::Line)? {
                said += 1;
                if said > limits.events {
                    return Err(Error::Flood { limit: limits.events });
                }
                match Frame::read(&line).map_err(|source| Error::Frame { at: said, source })? {
                    Frame::Done(done) => return Ok(done),
                    Frame::Event { tag, fields } => Self::relay(&tag, fields, events, said)?,
                }
            }
        }
    }

    /// Relays an event of the builder; its own start and finish are replaced by this side's.
    fn relay(
        tag: &str,
        fields: serde_json::Map<String, serde_json::Value>,
        events: &mut impl Events,
        at: usize,
    ) -> Result<(), Error<C::Error, B::Error>> {
        if matches!(tag, "started" | "finished") {
            return Ok(());
        }
        let was = tag.parse::<Tag>().map_err(|source| Error::Tag { at, source })?;
        events.event(Event::Relayed(Relayed { was, body: fields }));
        Ok(())
    }

    /// Reads the manifest the builder says it stored and every blob it names, from the store, so
    /// each is checked against its hash by this side and not taken on the builder's word.
    async fn verify(&self, request: &Request, manifest: Hash) -> Result<Built, Error<C::Error, B::Error>> {
        let held = self.blobs.get(&request.tenant, manifest).await.map_err(Error::Stored)?;
        let held = held.ok_or(Error::Absent { blob: manifest })?;
        let canonical = held.all().await.map_err(Error::Stored)?;
        let parsed =
            Manifest::from_canonical(&canonical).map_err(|source| Error::Manifest { blob: manifest, source })?;
        let mut seen = std::collections::BTreeSet::new();
        let mut total = 0_u64;
        for entry in parsed.entries() {
            if !seen.insert(entry.blob()) {
                continue;
            }
            let held = self.blobs.get(&request.tenant, entry.blob()).await.map_err(Error::Stored)?;
            let mut held = held.ok_or(Error::Absent { blob: entry.blob() })?;
            while let Some(chunk) = held.chunk().await.map_err(Error::Stored)? {
                total = total.saturating_add(chunk.len() as u64);
            }
        }
        Ok(Built { manifest: parsed, bytes: Bytes(total) })
    }

    /// The repository the build reads, when its source is a git repository.
    fn repo(source: &build::Source) -> Result<Option<Repo>, Error<C::Error, B::Error>> {
        match source {
            build::Source::Git { url, .. } => url.to_string().parse().map(Some).map_err(Error::Repo),
            _ => Ok(None),
        }
    }

    /// Everything of a build but its first and last event.
    async fn attempt(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, Error<C::Error, B::Error>> {
        let job = Job::of(request).map_err(Error::Unsupported)?;
        let repo = Self::repo(&request.source)?;
        let forges = repo.iter().map(Repo::host).filter(|host| self.settings.forges.contains(host)).cloned().collect();
        let spec = Spec {
            build: request.build,
            tenant: request.tenant.clone(),
            gateway: self.settings.gateway.clone(),
            forges,
            repo,
        };
        self.containers.start(&spec).await.map_err(Error::Start)?;
        let body = serde_json::to_vec(&job).map_err(Error::Job)?;
        let answer = self.containers.post(body).await.map_err(Error::Post)?;
        match self.listen(answer, events).await? {
            Done::Refused => Ok(Outcome::Refused),
            Done::Failed { chain } => Err(Error::Builder { chain }),
            Done::Built { manifest } => self.verify(request, manifest).await.map(Outcome::Built),
        }
    }
}

impl<C: Containers, K: Clock, B: Blob> Build for Container<C, K, B> {
    type Error = Error<C::Error, B::Error>;

    async fn run(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, build::Error<Self::Error>> {
        let from = self.clock.now().as_millisecond();
        let reference = match &request.source {
            build::Source::Git { revision, .. } => revision.clone(),
            _ => None,
        };
        events.event(Event::Started { build: request.build, trigger: request.trigger, reference });
        let result = self.attempt(request, events).await;
        // the container is stopped whatever happened, so a build never leaves one running
        let stopped = self.containers.stop().await;
        let result = match (result, stopped) {
            (Ok(outcome), Ok(())) => Ok(outcome),
            (Ok(_), Err(source)) => Err(Error::Stop { source }),
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(source)) => Err(Error::Stuck { first: Box::new(error), source }),
        };
        let status = match &result {
            Ok(Outcome::Built(_)) => Status::Succeeded,
            Ok(_) => Status::Refused,
            Err(_) => Status::Failed,
        };
        events.event(Event::Finished { status, wall: self.wall(from) });
        match result {
            Err(Error::Unsupported(unsupported)) => Err(build::Error::Unsupported { kind: unsupported.kind }),
            other => other.map_err(|source| build::Error::Backend { source }),
        }
    }
}
