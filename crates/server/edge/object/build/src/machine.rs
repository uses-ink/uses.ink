//! The state machine of one handle's builds.

use std::time::Duration;

use build::{BuildId, Event, Status};

use crate::limits::Limits;
use crate::ring::{Cursor, Page, Ring};
use crate::state::{Ending, Last, Reason, Row, Run, State, Wait};
use serde::{Deserialize, Serialize};

use crate::Time;

/// A request to begin an attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    /// The build.
    pub build: BuildId,
    /// The queue's count of this delivery: one is the first.
    pub attempt: u32,
    /// What time it is.
    pub now: Time,
}

/// What an attempt that was asked for does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Started {
    /// The attempt begins now; the caller starts the builder. A build that was running and had
    /// gone silent was reaped first, said here.
    Fresh {
        /// The lease the attempt holds until it is heard from.
        lease: Time,
        /// The attempt that was found dead, if one was.
        reaped: Option<Reaped>,
    },
    /// This very attempt is running already: a redelivery. Nothing starts.
    Again {
        /// When its lease ends.
        lease: Time,
    },
}

/// Why an attempt is not begun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// Another build of the handle is running.
    Busy {
        /// Which.
        running: BuildId,
        /// When its lease ends: the earliest it can be gone.
        until: Time,
    },
    /// This build failed and is waited for.
    Waiting {
        /// The first moment it is taken again.
        until: Time,
    },
    /// This build ended already: the delivery is a late copy.
    Ended {
        /// How.
        how: Ending,
    },
    /// The delivery was tried as many times as a build may be.
    Exhausted {
        /// The attempt the delivery carries.
        attempt: u32,
    },
    /// An attempt is counted from one.
    Uncounted,
}

/// A running attempt reported by someone who does not hold it: another build's, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stale {
    /// The build the report was about.
    pub build: BuildId,
}

/// What follows a failed attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Next {
    /// Try again: the delivery goes back to the queue for this long.
    Retry {
        /// The wait.
        after: Duration,
    },
    /// No attempt is left: the job fails.
    GiveUp,
}

/// How an attempt that finished came out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// A deploy was made.
    Succeeded,
    /// The site does not build.
    Refused,
    /// The builder failed.
    Failed,
}

/// What finishing an attempt did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Finished {
    /// The build is over.
    Over(Ending),
    /// The attempt failed.
    Failed(Next),
}

/// An attempt found dead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaped {
    /// The build.
    pub build: BuildId,
    /// Its attempt.
    pub attempt: u32,
    /// What it died of.
    pub why: Reason,
    /// What follows.
    pub next: Next,
}

/// What stopping a build did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Cancelled {
    /// The running attempt is over: the caller stops its container.
    Stopped,
    /// A build that waited to be tried again is withdrawn.
    Withdrawn,
    /// It had ended already.
    Already(Ending),
    /// This object holds no such build.
    Unknown,
}

/// One handle's builds: one running at a time.
#[derive(Clone, Debug)]
pub struct Machine {
    limits: Limits,
    state: State,
    ring: Ring,
}

impl Machine {
    /// A machine with nothing to do.
    pub fn new(limits: Limits) -> Self {
        Self { limits, state: State::Idle, ring: Ring::new(limits.ring, 0) }
    }

    /// A machine as the object found it in storage: the ring is empty, and numbers go on from
    /// where they were, so a reader that was in the middle of the log is told it was cut.
    pub fn restore(limits: Limits, row: Row) -> Self {
        let mut ring = Ring::new(limits.ring, row.next);
        if let Some(build) = row.logged {
            ring.reset(build);
        }
        Self { limits, state: row.state, ring }
    }

    /// What to write to storage.
    pub fn row(&self) -> Row {
        Row { state: self.state, next: self.ring.next(), logged: self.ring.build() }
    }

    /// What it is doing.
    pub const fn state(&self) -> &State {
        &self.state
    }

    /// The limits.
    pub const fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The live log.
    pub const fn ring(&self) -> &Ring {
        &self.ring
    }

    fn running(&self, build: BuildId) -> Result<Run, Stale> {
        match self.state {
            State::Running(run) if run.build == build => Ok(run),
            _ => Err(Stale { build }),
        }
    }

    /// The moment a running attempt is taken for dead: its lease, or its wall time if sooner.
    fn deadline(&self, run: &Run) -> Time {
        run.lease.first(run.started.after(self.limits.wall))
    }

    /// Plans what follows `attempt` of `build` failing for `why`, and records it.
    fn failed(&mut self, (build, attempt): (BuildId, u32), why: Reason, now: Time) -> Next {
        if attempt < self.limits.attempts {
            let after = self.limits.backoff.after(attempt);
            self.state = State::Waiting(Wait { build, attempt, why, until: now.after(after) });
            Next::Retry { after }
        } else {
            self.state = State::Ended(Last { build, attempt, at: now, how: Ending::Failed(why) });
            Next::GiveUp
        }
    }

    /// The log ends with a `Finished` the readers can stop at.
    fn close(&mut self, status: Status, run: &Run, now: Time) {
        self.ring.push(Event::Finished { status, wall: now.since(run.started) });
    }

    /// Finds an attempt that went silent or ran too long, and ends it with a row that says so.
    pub fn reap(&mut self, now: Time) -> Option<Reaped> {
        let State::Running(run) = self.state else { return None };
        let why = if now >= run.started.after(self.limits.wall) {
            Reason::WallExceeded
        } else if now >= run.lease {
            Reason::LeaseExpired
        } else {
            return None;
        };
        self.close(Status::Failed, &run, now);
        let next = self.failed((run.build, run.attempt), why, now);
        Some(Reaped { build: run.build, attempt: run.attempt, why, next })
    }

    /// Begins an attempt, or says why not. The same attempt asked twice is begun once.
    pub fn start(&mut self, ask: Start) -> Result<Started, Refused> {
        if ask.attempt == 0 {
            return Err(Refused::Uncounted);
        }
        if ask.attempt > self.limits.attempts {
            return Err(Refused::Exhausted { attempt: ask.attempt });
        }
        let reaped = self.reap(ask.now);
        match self.state {
            State::Running(run) if run.build == ask.build => return Ok(Started::Again { lease: run.lease }),
            State::Running(run) => return Err(Refused::Busy { running: run.build, until: self.deadline(&run) }),
            State::Waiting(wait) if wait.build == ask.build && ask.now < wait.until => {
                return Err(Refused::Waiting { until: wait.until });
            }
            State::Ended(last) if last.build == ask.build => return Err(Refused::Ended { how: last.how }),
            State::Idle | State::Waiting(_) | State::Ended(_) => {}
        }
        if self.ring.build() != Some(ask.build) {
            self.ring.reset(ask.build);
        }
        let lease = ask.now.after(self.limits.lease);
        self.state = State::Running(Run { build: ask.build, attempt: ask.attempt, started: ask.now, lease });
        Ok(Started::Fresh { lease, reaped })
    }

    /// Keeps an event of the running build and renews its lease, never past its wall time.
    pub fn emit(&mut self, build: BuildId, event: Event, now: Time) -> Result<u64, Stale> {
        let mut run = self.running(build)?;
        run.lease = now.after(self.limits.lease).first(run.started.after(self.limits.wall));
        self.state = State::Running(run);
        Ok(self.ring.push(event))
    }

    /// Renews the lease of the running build without an event: the builder is alive and quiet.
    pub fn beat(&mut self, build: BuildId, now: Time) -> Result<Time, Stale> {
        let mut run = self.running(build)?;
        run.lease = now.after(self.limits.lease).first(run.started.after(self.limits.wall));
        self.state = State::Running(run);
        Ok(run.lease)
    }

    /// Ends the running attempt as `outcome` says. A failure with attempts left is a wait.
    pub fn finish(&mut self, build: BuildId, outcome: Outcome, now: Time) -> Result<Finished, Stale> {
        let run = self.running(build)?;
        let how = match outcome {
            Outcome::Succeeded => Ending::Succeeded,
            Outcome::Refused => Ending::Refused,
            Outcome::Failed => {
                self.close(Status::Failed, &run, now);
                return Ok(Finished::Failed(self.failed((build, run.attempt), Reason::Errored, now)));
            }
        };
        self.close(if how == Ending::Succeeded { Status::Succeeded } else { Status::Refused }, &run, now);
        self.state = State::Ended(Last { build, attempt: run.attempt, at: now, how });
        Ok(Finished::Over(how))
    }

    /// Stops `build`: whatever it was doing, it ends as cancelled and takes no more attempts.
    pub fn cancel(&mut self, build: BuildId, now: Time) -> Cancelled {
        let ended = |attempt| Last { build, attempt, at: now, how: Ending::Failed(Reason::Cancelled) };
        match self.state {
            State::Running(run) if run.build == build => {
                self.close(Status::Failed, &run, now);
                self.state = State::Ended(ended(run.attempt));
                Cancelled::Stopped
            }
            State::Waiting(wait) if wait.build == build => {
                self.state = State::Ended(ended(wait.attempt));
                Cancelled::Withdrawn
            }
            State::Ended(last) if last.build == build => Cancelled::Already(last.how),
            State::Idle | State::Running(_) | State::Waiting(_) | State::Ended(_) => Cancelled::Unknown,
        }
    }

    /// The first moment something must happen without being asked: a lease ends, a wait ends.
    pub fn wake(&self) -> Option<Time> {
        match &self.state {
            State::Running(run) => Some(self.deadline(run)),
            State::Waiting(wait) => Some(wait.until),
            State::Idle | State::Ended(_) => None,
        }
    }

    /// Up to a page of the log of `build` from `from`, and whether it is over.
    pub fn read(&self, build: BuildId, from: Option<Cursor>) -> Page {
        let page = self.ring.read(build, from, self.limits.page);
        match page {
            Page::Events { entries, next, .. } => {
                let over = match self.state {
                    State::Running(_) => false,
                    State::Waiting(wait) => wait.build == build,
                    State::Ended(last) => last.build == build,
                    State::Idle => true,
                };
                let ended = over && next.0 >= self.ring.next();
                Page::Events { entries, next, ended }
            }
            other => other,
        }
    }
}
