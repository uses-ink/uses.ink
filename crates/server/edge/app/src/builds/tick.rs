//! What a Cron tick and a queue wake-up do (decision 0283).
//!
//! The queue is the rows of D1 and a message on Cloudflare Queues only wakes a consumer
//! (decision 0132), so a tick and a wake-up do the same second half: hand every delivery that is
//! due to the build object of its handle. The tick does a first half of its own, the watch poll:
//! one window of the watched sites is asked where its branch is, and a site that moved queues a
//! build through the control plane, the same queue the `/v1/hooks` route queues into, since both
//! are the one `Control` over the Worker's ports. A wake-up that was lost is covered by the next
//! tick, which drains the queue whether or not it queued anything.

use std::time::Duration;

use build::BuildId;
use control::{Received, Routed};
use edge_worker::{Begin, Platform, Taken};
use model::git::Network;
use queue::Delivery;
use watch::{Interval, Previews, Watch, Window};
use watch_worker::{Fetching, Smart};
use worker::{Env, Method, Request, RequestInit, Result};

use super::Stack;

/// What one drain of the queue did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Drained {
    /// Deliveries a build object accepted.
    pub(crate) started: usize,
    /// Deliveries held back until the handle's builder is free, or the build's backoff is over.
    pub(crate) deferred: usize,
    /// Deliveries that named nothing a plane can work, or a build that ended: removed.
    pub(crate) dropped: usize,
}

/// A Cron tick: the poll of one window of sites, then a drain.
pub(crate) struct Tick<'a> {
    env: &'a Env,
    stack: Stack,
}

impl<'a> Tick<'a> {
    /// A tick over `env`.
    pub(crate) fn of(env: &'a Env) -> Result<Self> {
        let stack = Stack::of(env).map_err(worker::Error::from)?;
        Ok(Self { env, stack })
    }

    /// Polls the window of this tick, whose start moves on by a window each minute so every
    /// watched site is asked in turn, and then drains the queue.
    pub(crate) async fn run(&self, scheduled: f64) -> Result<Drained> {
        let size = self.stack.settings.sites;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a Cron time is a positive count of milliseconds, far under 2^53"
        )]
        let minute = (scheduled / 60_000.0).max(0.0) as usize;
        let heads = Smart::new(Fetching, Network::On);
        let mut watch = Watch::new(&self.stack.control, heads, (Platform, Platform), Interval::default())
            .with_previews(Previews::DEFAULT)
            .with_window(Window { start: minute.saturating_mul(size), size });
        let round = watch.step().await;
        if let Some(listing) = &round.listing {
            worker::console_error!("watch: the sites could not be listed: {listing}");
        }
        worker::console_log!("watch: {} sites polled, {} branches", round.polled.len(), round.branched.len());
        Wake::of(self.env, &self.stack).drain().await
    }
}

/// The hand-out of due deliveries to build objects.
pub(crate) struct Wake<'a> {
    env: &'a Env,
    stack: &'a Stack,
}

impl<'a> Wake<'a> {
    /// The longest a delivery is held back, and the shortest.
    const HOLD: (Duration, Duration) = (Duration::from_secs(1), Duration::from_mins(10));

    /// A hand-out over `env`.
    pub(crate) const fn of(env: &'a Env, stack: &'a Stack) -> Self {
        Self { env, stack }
    }

    /// Hands out up to `BUILD_BATCH` deliveries, one at a time, until the queue has none due.
    pub(crate) async fn drain(&self) -> Result<Drained> {
        let mut drained = Drained::default();
        for _ in 0..self.stack.settings.batch {
            let now = self.stack.clock_now();
            let received = self.stack.control.receive(now, self.stack.settings.hold).await;
            match received.map_err(|error| worker::Error::RustError(error.to_string()))? {
                Received::Routed(routed) => self.hand(*routed, &mut drained).await?,
                Received::Dropped(_) => drained.dropped += 1,
                _ => break,
            }
        }
        Ok(drained)
    }

    /// Gives one delivery to the object of its handle, and settles it as the object answers.
    async fn hand(&self, routed: Routed, drained: &mut Drained) -> Result<()> {
        let Routed { delivery, handle, build, .. } = routed;
        let begin = Begin { build, delivery: delivery.id.0, attempt: delivery.attempt };
        let stub = self.env.durable_object("BUILDS")?.get_by_name(handle.as_ref())?;
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_body(Some(serde_json::to_string(&begin)?.into()));
        let mut answer =
            stub.fetch_with_request(Request::new_with_init("https://builds.invalid/start", &init)?).await?;
        let taken: Taken = answer.json().await?;
        let now = self.stack.clock_now();
        match taken {
            Taken::Accepted { .. } | Taken::Again => drained.started += 1,
            Taken::Busy { until } | Taken::Waiting { until } => {
                let wait = Duration::from_millis(until.saturating_sub(self.stack.millis()));
                self.defer(&delivery, wait.clamp(Self::HOLD.0, Self::HOLD.1), build).await?;
                drained.deferred += 1;
            }
            _ => {
                // the build ended, ran out of attempts or counts none: the control plane settles it
                self.stack
                    .control
                    .give_back(&delivery, now)
                    .await
                    .map_err(|error| worker::Error::RustError(error.to_string()))?;
                drained.dropped += 1;
            }
        }
        Ok(())
    }

    async fn defer(&self, delivery: &Delivery, wait: Duration, build: BuildId) -> Result<()> {
        worker::console_log!("build {build} waits {wait:?} for its handle");
        self.stack
            .control
            .defer(delivery, self.stack.clock_now(), wait)
            .await
            .map_err(|error| worker::Error::RustError(error.to_string()))
    }
}
