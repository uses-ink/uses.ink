//! The machine behind a lock, in the object's words.

use std::sync::{Mutex, MutexGuard, PoisonError};

use build::{BuildId, Event, Events};
use clock::Clock;
use edge_object_build::{Cancelled, Cursor, Finished, Limits, Machine, Outcome, Page, Reaped, Row, Stale, Start, Time};

use super::{Begin, Log, Taken};

/// One handle's builds.
#[derive(Debug)]
pub struct Building {
    machine: Mutex<Machine>,
}

impl Building {
    /// A fresh object.
    pub fn new(limits: Limits) -> Self {
        Self { machine: Mutex::new(Machine::new(limits)) }
    }

    /// An object rebuilt from the row it stored.
    pub fn restore(limits: Limits, row: Row) -> Self {
        Self { machine: Mutex::new(Machine::restore(limits, row)) }
    }

    fn machine(&self) -> MutexGuard<'_, Machine> {
        self.machine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What to store.
    pub fn row(&self) -> Row {
        self.machine().row()
    }

    /// The state machine's own state, for a person reading the row.
    pub fn state(&self) -> edge_object_build::State {
        *self.machine().state()
    }

    /// Takes a delivery, or says why not.
    pub fn begin(&self, begin: Begin, now: Time) -> Taken {
        self.machine().start(Start { build: begin.build, attempt: begin.attempt, now }).into()
    }

    /// A sink for the events of `build`, each timed by `clock`.
    pub fn live<'a, K: Clock>(&'a self, build: BuildId, clock: &'a K) -> Live<'a, K> {
        Live { building: self, build, clock }
    }

    /// Ends the running attempt.
    pub fn done(&self, build: BuildId, outcome: Outcome, now: Time) -> Result<Finished, Stale> {
        self.machine().finish(build, outcome, now)
    }

    /// Stops `build`.
    pub fn cancel(&self, build: BuildId, now: Time) -> Cancelled {
        self.machine().cancel(build, now)
    }

    /// Ends an attempt that went silent or ran too long.
    pub fn reap(&self, now: Time) -> Option<Reaped> {
        self.machine().reap(now)
    }

    /// When the object must wake without being asked.
    pub fn wake(&self) -> Option<Time> {
        self.machine().wake()
    }

    /// A page of the live log of `build` from `from`, as NDJSON.
    pub fn read(&self, build: BuildId, from: Option<u64>) -> Log {
        match self.machine().read(build, from.map(Cursor)) {
            Page::Events { entries, next, ended } => {
                let mut body = Vec::new();
                for entry in &entries {
                    if serde_json::to_writer(&mut body, &entry.event).is_ok() {
                        body.push(b'\n');
                    }
                }
                Log::Lines { body, next: next.0, ended }
            }
            Page::Truncated { asked, oldest } => Log::Cut { asked: asked.0, oldest: oldest.0 },
            _ => Log::Absent,
        }
    }
}

/// Where a running build's events go: the ring of its object, each one renewing the lease.
#[derive(Debug)]
pub struct Live<'a, K> {
    building: &'a Building,
    build: BuildId,
    clock: &'a K,
}

impl<K: Clock> Events for Live<'_, K> {
    fn event(&mut self, event: Event) {
        let now = Time(u64::try_from(self.clock.now().as_millisecond()).unwrap_or(0));
        // a build that was reaped or cancelled under the builder is stale: its events are dropped,
        // and the settlement says it
        let _unheard = self.building.machine().emit(self.build, event, now);
    }
}
