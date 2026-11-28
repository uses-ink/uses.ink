//! The builder a Worker has until a container is configured: it says so, as a failed build.

use std::fmt;
use std::time::Duration;

use build::{Build, Event, Events, Outcome, Request, Status};

/// No container is configured for this Worker.
#[derive(Debug)]
pub(crate) struct NoContainer;

impl fmt::Display for NoContainer {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("no container is configured for this Worker, so nothing can build (decision 0281)")
    }
}

impl std::error::Error for NoContainer {}

/// A builder that starts a log and fails it.
#[derive(Debug)]
pub(crate) struct Unbuilt;

impl Build for Unbuilt {
    type Error = NoContainer;

    #[expect(clippy::unused_async_trait_impl, reason = "the trait is async; this builder finishes at once")]
    async fn run(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, build::Error<NoContainer>> {
        let reference = match &request.source {
            build::Source::Git { revision, .. } => revision.clone(),
            _ => None,
        };
        events.event(Event::Started { build: request.build, trigger: request.trigger, reference });
        events.event(Event::Finished { status: Status::Failed, wall: Duration::ZERO });
        Err(build::Error::Backend { source: NoContainer })
    }
}
