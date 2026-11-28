//! The build log: one typed event stream (decision 0023).

use std::time::Duration;

use model::{AnyDecision, Bytes, DeployId, Diagnostic, Notice, Observed, Version};
use serde::{Deserialize, Serialize};

use crate::{BuildId, Revision};

/// What set a build off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Trigger {
    /// Someone asked for it.
    Manual,
    /// A forge told us the source changed.
    Push,
    /// The poll found the source changed.
    Poll,
    /// Someone uploaded the source.
    Upload,
}

impl std::fmt::Display for Trigger {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::Manual => "manual",
            Self::Push => "push",
            Self::Poll => "poll",
            Self::Upload => "upload",
        })
    }
}

/// How a build ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Status {
    /// A deploy was made.
    Succeeded,
    /// The site did not build, and the log says why. No deploy.
    Refused,
    /// The builder failed. No deploy.
    Failed,
}

/// The name an event of a log is tagged with: lower-case words joined by hyphens.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Tag(String);

impl Tag {
    /// The most characters a tag has.
    pub const MAX: usize = 32;

    /// The tag as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Text that is no event tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TagError {
    /// Empty, or longer than [`Tag::MAX`].
    Length {
        /// How long it is.
        found: usize,
    },
    /// A character that is not a lower-case letter or a hyphen, at this byte offset.
    Character {
        /// The byte offset.
        at: usize,
    },
}

impl std::fmt::Display for TagError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Length { found } => write!(out, "an event tag has 1 to {} characters, not {found}", Tag::MAX),
            Self::Character { at } => write!(out, "byte {at} of the event tag is not a lower-case letter or a hyphen"),
        }
    }
}

impl std::error::Error for TagError {}

impl std::str::FromStr for Tag {
    type Err = TagError;

    fn from_str(text: &str) -> Result<Self, TagError> {
        if text.is_empty() || text.len() > Self::MAX {
            return Err(TagError::Length { found: text.len() });
        }
        match text.bytes().position(|byte| !byte.is_ascii_lowercase() && byte != b'-') {
            Some(at) => Err(TagError::Character { at }),
            None => Ok(Self(text.to_owned())),
        }
    }
}

/// An event a builder in another process said, kept as it said it. The model's problems are not
/// read back from text yet (`Diagnostic` has no `Deserialize`), so the host that relays a
/// container's log keeps each line whole: what the event was, and its fields. When the model
/// reads back, a relayed event becomes the variant it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Relayed {
    /// What the builder called the event.
    pub was: Tag,
    /// Its fields, as the builder wrote them.
    pub body: serde_json::Map<String, serde_json::Value>,
}

/// One entry of a build's log. The same entries show in the terminal, the dashboard, storage
/// (as NDJSON in the blob store) and forge commit statuses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Event {
    /// The build began.
    Started {
        /// Which build.
        build: BuildId,
        /// What set it off.
        trigger: Trigger,
        /// The revision the build asked its git source for, as the site names it: a branch, a tag
        /// or a commit. None for the repository's default branch and for a source that is no
        /// repository.
        reference: Option<Revision>,
    },
    /// The source was read into a snapshot.
    SourceFetched {
        /// The version the snapshot is of.
        version: Version,
        /// How many files it holds.
        files: u64,
        /// How many bytes they hold.
        bytes: Bytes,
        /// What the source could and could not do.
        observed: Observed,
    },
    /// The engine recorded a decision.
    Decided(AnyDecision),
    /// The engine found a problem.
    Diagnosed(Diagnostic),
    /// The engine said something that is not a problem: a default chosen, a cache cold.
    Noticed(Notice),
    /// The site was rendered.
    Rendered {
        /// How many files the deploy serves.
        files: u64,
        /// How many bytes they hold.
        bytes: Bytes,
    },
    /// The deploy went live. The builder never says this: the control plane does, after it
    /// writes the pointer.
    Published {
        /// The deploy that is live now.
        deploy: DeployId,
        /// The one it replaced.
        previous: Option<DeployId>,
        /// How long until every reader sees it.
        visible_within: Duration,
    },
    /// An event the builder said in a container, kept whole.
    Relayed(Relayed),
    /// The build stopped for this reason.
    Refused(Diagnostic),
    /// The build ended.
    Finished {
        /// How.
        status: Status,
        /// How long it took.
        wall: Duration,
    },
}

/// Where a build's events go.
pub trait Events {
    /// Takes the next event, in order.
    fn event(&mut self, event: Event);
}

impl Events for Vec<Event> {
    fn event(&mut self, event: Event) {
        self.push(event);
    }
}

impl logging::Kind for Trigger {
    fn kind(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Push => "push",
            Self::Poll => "poll",
            Self::Upload => "upload",
        }
    }
}

impl logging::Kind for Status {
    fn kind(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Refused => "refused",
            Self::Failed => "failed",
        }
    }
}
