//! The events of builds that run in this process, kept while they run so a page or a command can
//! read them before the build ends (decision 0300). A build's log is stored when it ends; until
//! then this is the only copy.
//!
//! [`Runs`] is the registry, bounded by [`Keeping`]: how many builds it remembers and how many
//! events of one. [`Watched`] wraps any [`Build`] and tells the registry each event as the builder
//! says it, so no adapter knows the registry exists.

use std::sync::{Arc, Mutex, PoisonError};

use crate::{Build, BuildId, Error, Event, Events, Outcome, Request};

/// How much a [`Runs`] keeps. Both numbers are the operator's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keeping {
    /// How many builds are remembered. A build that ended is forgotten, oldest first, to make room
    /// for a new one: its stored log is the record.
    pub builds: usize,
    /// How many events of one build are kept. Later events are counted, not kept.
    pub events: usize,
}

impl Keeping {
    /// The most builds remembered by default.
    pub const BUILDS: usize = 16;
    /// The most events of one build kept by default.
    pub const EVENTS: usize = 5000;
}

impl Default for Keeping {
    fn default() -> Self {
        Self { builds: Self::BUILDS, events: Self::EVENTS }
    }
}

/// What a read of a running build finds.
#[derive(Clone, Debug, PartialEq)]
pub struct Tail {
    /// The events from the position asked for, in order.
    pub events: Vec<Event>,
    /// The position to ask for next: how many events the reader has now seen.
    pub next: usize,
    /// How many events were said after the limit and not kept.
    pub cut: u64,
}

#[derive(Debug)]
struct Run {
    build: BuildId,
    events: Vec<Event>,
    cut: u64,
    open: bool,
}

/// The builds this process runs, and what they said so far.
#[derive(Debug)]
pub struct Runs {
    keeping: Keeping,
    runs: Mutex<Vec<Run>>,
}

impl Runs {
    /// An empty registry that keeps what `keeping` says.
    pub const fn new(keeping: Keeping) -> Self {
        Self { keeping, runs: Mutex::new(Vec::new()) }
    }

    /// What it keeps.
    pub const fn keeping(&self) -> Keeping {
        self.keeping
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, Vec<Run>> {
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `build` starts. The oldest build that ended is forgotten when the registry is full, and a
    /// build that began before is begun again from nothing.
    pub fn begin(&self, build: BuildId) {
        let mut runs = self.guard();
        runs.retain(|run| run.build != build);
        while runs.len() >= self.keeping.builds {
            match runs.iter().position(|run| !run.open) {
                Some(oldest) => {
                    runs.remove(oldest);
                }
                None => break,
            }
        }
        runs.push(Run { build, events: Vec::new(), cut: 0, open: true });
    }

    /// `build` said `event`.
    pub fn push(&self, build: BuildId, event: Event) {
        let mut runs = self.guard();
        if let Some(run) = runs.iter_mut().find(|run| run.build == build) {
            if run.events.len() < self.keeping.events {
                run.events.push(event);
            } else {
                run.cut = run.cut.saturating_add(1);
            }
        }
    }

    /// `build` ended: it stays readable until the registry needs the room.
    pub fn end(&self, build: BuildId) {
        if let Some(run) = self.guard().iter_mut().find(|run| run.build == build) {
            run.open = false;
        }
    }

    /// What `build` has said from position `from` on, or `None` when it is not here: it has not
    /// started, it ran in another process, or it was forgotten.
    pub fn tail(&self, build: BuildId, from: usize) -> Option<Tail> {
        let runs = self.guard();
        let run = runs.iter().find(|run| run.build == build)?;
        let events = run.events.get(from..).unwrap_or_default().to_vec();
        Some(Tail { next: from.max(run.events.len()), events, cut: run.cut })
    }
}

/// A builder that tells a [`Runs`] what it says, and passes everything on.
#[derive(Debug)]
pub struct Watched<B> {
    inner: B,
    runs: Arc<Runs>,
}

impl<B> Watched<B> {
    /// `inner`, its events also kept in `runs`.
    pub const fn new(inner: B, runs: Arc<Runs>) -> Self {
        Self { inner, runs }
    }
}

/// The events of one build on their way to a reader and to the registry.
struct Tee<'a, E> {
    runs: &'a Runs,
    build: BuildId,
    onward: &'a mut E,
}

impl<E: Events> Events for Tee<'_, E> {
    fn event(&mut self, event: Event) {
        self.runs.push(self.build, event.clone());
        self.onward.event(event);
    }
}

impl<B: Build> Build for Watched<B> {
    type Error = B::Error;

    async fn run(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, Error<Self::Error>> {
        self.runs.begin(request.build);
        let mut tee = Tee { runs: &self.runs, build: request.build, onward: events };
        let outcome = self.inner.run(request, &mut tee).await;
        self.runs.end(request.build);
        outcome
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{Status, Trigger};
    use std::time::Duration;

    fn id(last: u8) -> BuildId {
        let mut bytes = [0_u8; 16];
        bytes[15] = last;
        BuildId::from_bytes(bytes)
    }

    fn started(build: BuildId) -> Event {
        Event::Started { build, trigger: Trigger::Manual, reference: None }
    }

    #[test]
    fn a_reader_gets_what_was_said_from_where_it_stopped() {
        let runs = Runs::new(Keeping::default());
        let build = id(1);
        assert_eq!(runs.tail(build, 0), None);
        runs.begin(build);
        runs.push(build, started(build));
        let first = runs.tail(build, 0).unwrap();
        assert_eq!((first.events.len(), first.next), (1, 1));
        runs.push(build, Event::Finished { status: Status::Succeeded, wall: Duration::ZERO });
        let rest = runs.tail(build, first.next).unwrap();
        assert_eq!((rest.events.len(), rest.next), (1, 2));
        assert_eq!(runs.tail(build, 9).unwrap().events.len(), 0);
    }

    #[test]
    fn events_over_the_limit_are_counted_and_the_oldest_ended_build_makes_room() {
        let runs = Runs::new(Keeping { builds: 2, events: 1 });
        let (one, two, three) = (id(1), id(2), id(3));
        runs.begin(one);
        runs.push(one, started(one));
        runs.push(one, started(one));
        assert_eq!(runs.tail(one, 0).unwrap().cut, 1);
        runs.end(one);
        runs.begin(two);
        runs.begin(three);
        assert_eq!(runs.tail(one, 0), None, "the build that ended is forgotten first");
        assert!(runs.tail(two, 0).is_some() && runs.tail(three, 0).is_some());
    }
}
