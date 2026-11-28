//! What crosses between the host that asks for a build and the builder in the container.
//!
//! The job goes in as one JSON object. The answer is NDJSON: a line for each event the builder
//! says, and a last line that says how it ended. An event line is the line the stored log has
//! (`{"event": ...}`), so a reader of either parses one format; the last line is `{"done": ...}`.

use blob::{Tenant, TenantError};
use build::{Branch, BuildId, Pin, Request, Revision, RevisionError, Source, Trigger};
use model::git::{Locator, LocatorError};
use model::{ExternalUrl, Hash};
use serde::{Deserialize, Serialize};

/// What the builder reads, in the words of the wire: a git source and a tree an upload sent are
/// the two a container can reach (a folder of the host's disk is not in it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Work {
    /// A git repository, over https, at a revision or its default branch.
    Git {
        /// Where.
        url: String,
        /// What, or the remote's default.
        revision: Option<String>,
    },
    /// A tree an upload sent: a blob of the tenant, and so is every file it lists.
    Bundle {
        /// The tree's hash.
        tree: Hash,
    },
}

/// The branch and commit of a preview build.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pinned {
    /// The branch.
    pub branch: String,
    /// The commit the poll saw it at.
    pub revision: String,
}

/// One build, as the builder takes it. It names no tenant and no credential: the tenant is the
/// gateway's, set where the container was started, and the builder holds nothing to write with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// The build.
    pub build: BuildId,
    /// What set it off.
    pub trigger: Trigger,
    /// What to read.
    pub work: Work,
    /// The preview's branch and commit, when it is one.
    pub pin: Option<Pinned>,
    /// Where the site will be served.
    pub base: ExternalUrl,
}

/// A request a container cannot take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unsupported {
    /// The kind of source it names.
    pub kind: build::Kind,
}

impl std::fmt::Display for Unsupported {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "a container cannot build a {} source", self.kind)
    }
}

impl std::error::Error for Unsupported {}

/// A job the builder cannot read back into a request.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unreadable {
    /// The repository address is not one.
    Locator(LocatorError),
    /// A revision or a branch is not one.
    Revision(RevisionError),
    /// The sentinel tenant is not a tenant: a bug in this crate.
    Tenant(TenantError),
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Locator(_) => out.write_str("the job's repository address is not usable"),
            Self::Revision(_) => out.write_str("the job's revision is not usable"),
            Self::Tenant(_) => out.write_str("the builder's tenant is not usable"),
        }
    }
}

impl std::error::Error for Unreadable {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Locator(source) => Some(source),
            Self::Revision(source) => Some(source),
            Self::Tenant(source) => Some(source),
        }
    }
}

impl Job {
    /// The tenant the builder's requests carry: a name only. The blobs it reads and writes are
    /// the gateway's tenant's, whatever it says.
    pub const TENANT: &'static str = "gateway";

    /// The job that builds `request`, or why a container cannot.
    pub fn of(request: &Request) -> Result<Self, Unsupported> {
        let work = match &request.source {
            // a `file://` repository is a path on the host, which the container does not have
            Source::Git { url, revision } if url.to_string().starts_with("https://") => {
                Work::Git { url: url.to_string(), revision: revision.as_ref().map(ToString::to_string) }
            }
            Source::Bundle(tree) => Work::Bundle { tree: *tree },
            other => return Err(Unsupported { kind: other.kind() }),
        };
        let pin = request
            .pin
            .as_ref()
            .map(|pin| Pinned { branch: pin.branch.to_string(), revision: pin.revision.to_string() });
        Ok(Self { build: request.build, trigger: request.trigger, work, pin, base: request.base.clone() })
    }

    /// The request the builder runs: the tenant is the sentinel [`Job::TENANT`].
    pub fn request(&self) -> Result<Request, Unreadable> {
        let source = match &self.work {
            Work::Git { url, revision } => Source::Git {
                url: url.parse::<Locator>().map_err(Unreadable::Locator)?,
                revision: revision.as_deref().map(str::parse::<Revision>).transpose().map_err(Unreadable::Revision)?,
            },
            Work::Bundle { tree } => Source::Bundle(*tree),
        };
        let pin = match &self.pin {
            Some(pin) => Some(Pin {
                branch: pin.branch.parse::<Branch>().map_err(Unreadable::Revision)?,
                revision: pin.revision.parse::<Revision>().map_err(Unreadable::Revision)?,
            }),
            None => None,
        };
        let tenant = Self::TENANT.parse::<Tenant>().map_err(Unreadable::Tenant)?;
        Ok(Request { build: self.build, tenant, trigger: self.trigger, source, pin, base: self.base.clone() })
    }
}

/// How the builder says it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "done", rename_all = "kebab-case")]
pub enum Done {
    /// A deploy was made: its manifest is the blob `manifest` (its hash is the deploy's id), and
    /// every blob the manifest names was put through the gateway before this line.
    Built {
        /// The manifest's hash.
        manifest: Hash,
    },
    /// The site does not build: the events before this say why, and nothing was kept.
    Refused,
    /// The builder itself failed, with its error and each cause under it.
    Failed {
        /// The error, then its causes.
        chain: Vec<String>,
    },
}

/// A line of the builder's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Frame {
    /// An event, with its tag and its fields as written.
    Event {
        /// The `event` tag.
        tag: String,
        /// The rest of the line's fields.
        fields: serde_json::Map<String, serde_json::Value>,
    },
    /// The last line.
    Done(Done),
}

/// A line that is neither an event nor a last line.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unframed {
    /// Not JSON, or not an object.
    Json(serde_json::Error),
    /// An object with neither an `event` nor a `done`.
    Neither,
    /// A `done` line that says nothing known.
    Done(serde_json::Error),
}

impl std::fmt::Display for Unframed {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(_) => out.write_str("the line is not a JSON object"),
            Self::Neither => out.write_str("the line has neither an `event` nor a `done`"),
            Self::Done(_) => out.write_str("the last line says nothing this host knows"),
        }
    }
}

impl std::error::Error for Unframed {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(source) | Self::Done(source) => Some(source),
            Self::Neither => None,
        }
    }
}

impl Frame {
    /// Reads one line.
    pub fn read(line: &[u8]) -> Result<Self, Unframed> {
        let mut fields: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(line).map_err(Unframed::Json)?;
        if fields.contains_key("done") {
            return serde_json::from_value(serde_json::Value::Object(fields)).map(Self::Done).map_err(Unframed::Done);
        }
        match fields.remove("event") {
            Some(serde_json::Value::String(tag)) => Ok(Self::Event { tag, fields }),
            _ => Err(Unframed::Neither),
        }
    }

    /// The line an event is written as: the line of the stored log.
    pub fn event(event: &build::Event) -> Result<Vec<u8>, serde_json::Error> {
        let mut line = serde_json::to_vec(event)?;
        line.push(b'\n');
        Ok(line)
    }

    /// The last line.
    pub fn last(done: &Done) -> Result<Vec<u8>, serde_json::Error> {
        let mut line = serde_json::to_vec(done)?;
        line.push(b'\n');
        Ok(line)
    }
}
