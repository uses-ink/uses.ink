//! A builder whose events are in the live log as they happen.

use build::{Build, Event, Events, Outcome, Request};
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

/// Two sinks, one event each.
struct Tee<'a, L, E> {
    live: L,
    kept: &'a mut E,
}

impl<L: Events, E: Events> Events for Tee<'_, L, E> {
    fn event(&mut self, event: Event) {
        self.live.event(event.clone());
        self.kept.event(event);
    }
}

impl<B: Build, K: Clock> Build for Streamed<'_, B, K> {
    type Error = B::Error;

    async fn run(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, build::Error<B::Error>> {
        let mut tee = Tee { live: self.building.live(request.build, self.clock), kept: events };
        self.inner.run(request, &mut tee).await
    }
}
