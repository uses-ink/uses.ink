//! The builder as a container runs it (decision 0282): one job in, the events and a last line out.
//!
//! [`Runner`] is the same pipeline [`Local`] runs, over blobs it reaches through the gateway. The
//! image's HTTP entry and the in-process [`crate::Fake`] both call it, so the conformance suite
//! exercises the code the container runs.

use std::error::Error;

use blob::Blob;
use build::{Build, Event, Events, Outcome};
use build_container::wire::{Done, Frame, Job};
use model::Hash;

use crate::Local;

/// Where the lines of an answer go.
pub trait Lines {
    /// Takes the next line, with its line ending.
    fn line(&mut self, line: Vec<u8>);
}

impl Lines for Vec<Vec<u8>> {
    fn line(&mut self, line: Vec<u8>) {
        self.push(line);
    }
}

/// An error and each cause under it, as the text the builder says for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain(pub Vec<String>);

impl Chain {
    /// The chain of `error`: itself, then its sources.
    pub fn of(error: &(dyn Error + 'static)) -> Self {
        let mut chain = vec![error.to_string()];
        let mut next = error.source();
        while let Some(cause) = next {
            chain.push(cause.to_string());
            next = cause.source();
        }
        Self(chain)
    }
}

/// Writes each event as a line of the stored log, and keeps the first it could not write.
struct Writer<'a, L> {
    out: &'a mut L,
    broken: Option<serde_json::Error>,
}

impl<L: Lines> Events for Writer<'_, L> {
    fn event(&mut self, event: Event) {
        match Frame::event(&event) {
            Ok(line) => self.out.line(line),
            Err(error) => {
                self.broken.get_or_insert(error);
            }
        }
    }
}

/// Runs the jobs of one container: its blobs are the gateway's.
#[derive(Debug)]
pub struct Runner<B> {
    blobs: B,
}

impl<B: Blob + Clone> Runner<B> {
    /// A runner that stores in `blobs`.
    pub const fn new(blobs: B) -> Self {
        Self { blobs }
    }

    /// Runs `job`, writing its events and a last line to `out`.
    pub async fn answer(&self, job: &Job, out: &mut impl Lines) {
        let done = self.make(job, out).await;
        match Frame::last(&done) {
            Ok(line) => out.line(line),
            Err(error) => {
                let chain = Chain::of(&error).0;
                out.line(Frame::last(&Done::Failed { chain }).unwrap_or_default());
            }
        }
    }

    async fn make(&self, job: &Job, out: &mut impl Lines) -> Done {
        let request = match job.request() {
            Ok(request) => request,
            Err(error) => return Done::Failed { chain: Chain::of(&error).0 },
        };
        let mut writer = Writer { out, broken: None };
        let result = Local::new(self.blobs.clone()).run(&request, &mut writer).await;
        if let Some(broken) = writer.broken {
            return Done::Failed { chain: Chain::of(&broken).0 };
        }
        match result {
            Ok(Outcome::Built(built)) => {
                let canonical = built.manifest.canonical();
                let hash = Hash::of(&canonical);
                match self.blobs.put(&request.tenant, hash, [canonical]).await {
                    Ok(_) => Done::Built { manifest: hash },
                    Err(error) => Done::Failed { chain: Chain::of(&error).0 },
                }
            }
            Ok(Outcome::Refused) => Done::Refused,
            Ok(_) => {
                Done::Failed { chain: vec!["the builder ended in an outcome this runner does not know".to_owned()] }
            }
            Err(error) => Done::Failed { chain: Chain::of(&error).0 },
        }
    }
}
