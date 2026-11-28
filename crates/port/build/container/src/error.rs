//! What a container build fails with.

use std::fmt;
use std::time::Duration;

use model::Hash;

use crate::RepoError;
use crate::lines::TooLong;
use crate::wire::{Unframed, Unsupported};

/// A build the container could not make, as opposed to a site that did not build. `C` is the
/// transport's error and `B` the blob store's.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error<C, B> {
    /// The request names a source a container cannot read.
    Unsupported(Unsupported),
    /// The source's repository is not one a build may read.
    Repo(RepoError),
    /// The job could not be written.
    Job(serde_json::Error),
    /// The container did not start.
    Start(C),
    /// The job did not reach the builder.
    Post(C),
    /// The builder's answer broke off.
    Read(C),
    /// The container was stopped, and failed to.
    Stop {
        /// The transport's error.
        source: C,
    },
    /// The build failed, and then the container could not be stopped either.
    Stuck {
        /// What the build failed with.
        first: Box<Self>,
        /// The transport's error from the stop.
        source: C,
    },
    /// The builder took longer than the wall time and the container was stopped.
    TimedOut {
        /// The limit.
        wall: Duration,
    },
    /// The answer ended without saying how the build ended.
    Cut {
        /// How many bytes of an unfinished line were held.
        held: usize,
    },
    /// A line of the answer is longer than the limit.
    Line(TooLong),
    /// The builder said more events than the limit.
    Flood {
        /// The limit.
        limit: usize,
    },
    /// A line of the answer is not one the host reads.
    Frame {
        /// Which line, counting from one.
        at: usize,
        /// What is wrong with it.
        source: Unframed,
    },
    /// An event's tag is not one an event has.
    Tag {
        /// Which line.
        at: usize,
        /// What is wrong with it.
        source: build::TagError,
    },
    /// The builder itself failed, and said so.
    Builder {
        /// Its error and each cause under it, as it wrote them.
        chain: Vec<String>,
    },
    /// The blob store failed when the host checked the deploy.
    Stored(blob::Error<B>),
    /// The builder says it stored a blob that the store does not hold.
    Absent {
        /// The blob.
        blob: Hash,
    },
    /// The manifest the builder stored is not a manifest.
    Manifest {
        /// The blob.
        blob: Hash,
        /// What is wrong with it.
        source: model::Canonical,
    },
}

impl<C, B> fmt::Display for Error<C, B> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(_) => out.write_str("a container cannot read this source"),
            Self::Repo(_) => out.write_str("the source's repository is not one a build may read"),
            Self::Job(_) => out.write_str("the job could not be written"),
            Self::Start(_) => out.write_str("the container did not start"),
            Self::Post(_) => out.write_str("the job did not reach the builder"),
            Self::Read(_) => out.write_str("the builder's answer broke off"),
            Self::Stop { .. } => out.write_str("the container could not be stopped"),
            Self::Stuck { .. } => out.write_str("the build failed and the container could not be stopped"),
            Self::TimedOut { wall } => write!(out, "the builder took longer than {wall:?} and was stopped"),
            Self::Cut { held } => {
                write!(out, "the answer ended without a last line ({held} bytes of a line were held)")
            }
            Self::Line(_) => out.write_str("the builder wrote a line that is too long"),
            Self::Flood { limit } => write!(out, "the builder said more than {limit} events"),
            Self::Frame { at, .. } => write!(out, "line {at} of the builder's answer is not one this host reads"),
            Self::Tag { at, .. } => write!(out, "line {at} of the builder's answer has an event tag no event has"),
            Self::Builder { chain } => write!(out, "the builder failed: {}", chain.join(": ")),
            Self::Stored(_) => out.write_str("the blob store failed when the deploy was checked"),
            Self::Absent { blob } => write!(out, "the builder said it stored {blob}, and the store does not hold it"),
            Self::Manifest { blob, .. } => {
                write!(out, "the blob {blob} the builder stored as the manifest is not a manifest")
            }
        }
    }
}

impl<C: std::error::Error + 'static, B: std::error::Error + 'static> std::error::Error for Error<C, B> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unsupported(source) => Some(source),
            Self::Repo(source) => Some(source),
            Self::Job(source) => Some(source),
            Self::Start(source) | Self::Post(source) | Self::Read(source) | Self::Stop { source } => Some(source),
            Self::Stuck { first, .. } => Some(first.as_ref()),
            Self::Line(source) => Some(source),
            Self::Frame { source, .. } => Some(source),
            Self::Tag { source, .. } => Some(source),
            Self::Stored(source) => Some(source),
            Self::Manifest { source, .. } => Some(source),
            Self::TimedOut { .. }
            | Self::Cut { .. }
            | Self::Flood { .. }
            | Self::Builder { .. }
            | Self::Absent { .. } => None,
        }
    }
}
