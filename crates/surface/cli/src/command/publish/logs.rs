//! `ink logs`: what a build said, as it says it (decision 0300). The events are the result, one
//! line each on stdout, so the command pipes; where the build is, and how it ended, is on stderr.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use build::BuildId;
use clap::Args;
use edge_api::view::BuildView as Built;
use serde::Serialize;
use serde_json::Value;

use super::follow::Follow;
use super::said::Said;
use crate::deploy::{Failure, Remote};
use crate::output::Io;
use crate::output::error::Error;
use crate::output::exit::Exit;
use crate::output::stage::{StageLine, Verb};

/// `ink logs [BUILD]`.
#[derive(Debug, Args)]
pub struct Logs {
    /// The build to read, by the start of its id. Without one, the build that is running or
    /// queued, or else the latest.
    pub build: Option<String>,
    /// Print what the build has said so far and stop, even when it still runs.
    #[arg(long)]
    pub no_wait: bool,
    /// Seconds to follow a running build before stopping; the build keeps going on the server.
    #[arg(long, value_name = "SECONDS", default_value_t = 300)]
    pub wait: u64,
    /// Milliseconds between two looks at the build.
    #[arg(long, value_name = "MS", default_value_t = 1000)]
    pub poll: u64,
    /// Which site, and how to reach it.
    #[command(flatten)]
    pub remote: Remote,
    /// The site's folder, from `-C`.
    #[arg(skip)]
    pub dir: PathBuf,
}

/// What `ink logs --json` prints: every event the run read.
#[derive(Debug, Serialize)]
struct Document<'a> {
    schema: &'static str,
    build: BuildId,
    /// Whether the build had not ended when the command stopped.
    open: bool,
    /// How many events the server did not keep.
    cut: u64,
    events: &'a [Value],
}

impl Logs {
    /// The schema of the document.
    const SCHEMA: &'static str = "uses.logs/v1";

    /// The build to read: the one named, the one that runs, or the latest.
    fn chosen(&self, known: &[Built]) -> Result<Built, Error> {
        if let Some(written) = &self.build {
            return Ok(Follow::find(known, written)?);
        }
        let running = known.iter().rev().find(|build| !build.state.ended());
        let latest = known.iter().max_by_key(|build| build.requested);
        Ok(running.or(latest).cloned().ok_or_else(|| Failure::Absent { build: "latest".to_owned() })?)
    }

    /// Reads the build's events, again and again while it runs and the wait allows.
    pub(crate) fn run(self, io: &mut Io<'_>) -> Result<Exit, Error> {
        let calls = self.remote.folder(&self.dir)?;
        let known = calls.block(calls.api.builds())?;
        let build = self.chosen(&known)?.id;
        let (started, wait) = (Instant::now(), Duration::from_secs(self.wait));
        let (mut said, mut from) = (Vec::<Value>::new(), 0_u64);
        loop {
            let tail = calls.block(calls.api.tail(build, from))?;
            from = tail.next;
            io.result(&Said(&tail.events))?;
            said.extend(tail.events);
            let stopped = self.no_wait && tail.open;
            if !tail.open || stopped {
                let word = if tail.open { "still running" } else { "ended" };
                io.stage(&StageLine::new(Verb::Followed, format!("build {build}, {word}")))?;
                io.json(&Document { schema: Self::SCHEMA, build, open: tail.open, cut: tail.cut, events: &said })?;
                return Ok(Exit::Done);
            }
            if started.elapsed() >= wait {
                return Err(Failure::Waited { build: build.to_string(), after: wait }.into());
            }
            std::thread::sleep(Duration::from_millis(self.poll));
        }
    }
}
