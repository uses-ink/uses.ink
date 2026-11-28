//! The live log: the events of the current build, each with a number that only grows.

use std::collections::VecDeque;

use build::{BuildId, Event};

/// A place in the log: the number of the next event a reader wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cursor(pub u64);

/// An event and its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its number: the first event of a handle's object is 0 and none is numbered twice.
    pub seq: u64,
    /// What happened.
    pub event: Event,
}

/// What a read of the log found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Page {
    /// Events from the cursor on, at most one page, and where to read next.
    Events {
        /// The events, in order, with no gap between them.
        entries: Vec<Entry>,
        /// The cursor to ask with next.
        next: Cursor,
        /// Whether the build has ended and this page reaches its last event.
        ended: bool,
    },
    /// The events asked for were pushed out of the ring: the log goes on from `oldest`, and the
    /// whole of it is in the stored log once the build ends.
    Truncated {
        /// What was asked for.
        asked: Cursor,
        /// The first event still kept.
        oldest: Cursor,
    },
    /// This object holds no live log of the build: it is not the one running, or it ended and was
    /// replaced. The stored log is the answer.
    Absent,
}

/// The events of one build, at most `bound` of them.
#[derive(Clone, Debug)]
pub struct Ring {
    bound: usize,
    build: Option<BuildId>,
    oldest: u64,
    kept: VecDeque<Event>,
}

impl Ring {
    /// An empty ring that keeps `bound` events, whose next event is numbered `next`.
    pub fn new(bound: usize, next: u64) -> Self {
        Self { bound: bound.max(1), build: None, oldest: next, kept: VecDeque::new() }
    }

    /// The build whose events are kept.
    pub const fn build(&self) -> Option<BuildId> {
        self.build
    }

    /// The number the next event gets.
    pub fn next(&self) -> u64 {
        self.oldest.saturating_add(self.kept.len() as u64)
    }

    /// How many events are kept.
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    /// Whether none is kept.
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// Starts the log of `build`: what was kept is gone, the numbers go on.
    pub fn reset(&mut self, build: BuildId) {
        self.oldest = self.next();
        self.kept.clear();
        self.build = Some(build);
    }

    /// Keeps `event`, pushing the oldest out when the ring is full. The number it got.
    pub fn push(&mut self, event: Event) -> u64 {
        if self.kept.len() >= self.bound {
            self.kept.pop_front();
            self.oldest = self.oldest.saturating_add(1);
        }
        let seq = self.next();
        self.kept.push_back(event);
        seq
    }

    /// Up to `max` events from `from` (the oldest kept when none), for the log of `build`.
    pub fn read(&self, build: BuildId, from: Option<Cursor>, max: usize) -> Page {
        if self.build != Some(build) {
            return Page::Absent;
        }
        let asked = from.unwrap_or(Cursor(self.oldest));
        if asked.0 < self.oldest {
            return Page::Truncated { asked, oldest: Cursor(self.oldest) };
        }
        let skip = usize::try_from(asked.0 - self.oldest).unwrap_or(usize::MAX);
        let entries: Vec<Entry> = self
            .kept
            .iter()
            .enumerate()
            .skip(skip)
            .take(max)
            .map(|(at, event)| Entry { seq: self.oldest.saturating_add(at as u64), event: event.clone() })
            .collect();
        let next = Cursor(entries.last().map_or(asked.0.min(self.next()), |entry| entry.seq.saturating_add(1)));
        Page::Events { entries, next, ended: false }
    }
}
