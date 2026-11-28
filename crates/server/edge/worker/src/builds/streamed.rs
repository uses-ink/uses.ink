//! A builder whose events are in the live log as they happen.

use build::{Build, BuildId, Event, Events, Outcome, Request};
use clock::Clock;

use super::Building;

/// `B`, with every event it says also sent to the ring of `building`.
#[derive(Debug)]
pub struct Streamed<'a, B, K> {
    inner: B,
    building: &'a Building,
    clock: &'a K,
}

impl<'a, B, K> Streamed<'a, B, K> {
    /// `inner`, streaming into `building`, its events timed by `clock`.
    pub const fn new(inner: B, building: &'a Building, clock: &'a K) -> Self {
        Self { inner, building, clock }
    }
}

/// Two sinks, one event each. What the egress handler told of the build is put in the kept sink
/// before the next event of the builder, so it is in the settled log, before its last event.
struct Tee<'a, L, E> {
    live: L,
    kept: &'a mut E,
    told: (&'a Building, BuildId),
}

impl<L: Events, E: Events> Events for Tee<'_, L, E> {
    fn event(&mut self, event: Event) {
        for noted in self.told.0.noted(self.told.1) {
            self.kept.event(noted);
        }
        self.live.event(event.clone());
        self.kept.event(event);
    }
}

impl<B: Build, K: Clock> Build for Streamed<'_, B, K> {
    type Error = B::Error;

    async fn run(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, build::Error<B::Error>> {
        let live = self.building.live(request.build, self.clock);
        let mut tee = Tee { live, kept: events, told: (self.building, request.build) };
        self.inner.run(request, &mut tee).await
    }
}
