//! What the object stores about its builds: enough to say, after it was evicted or crashed,
//! what was running and why it stopped.

use build::BuildId;
use serde::{Deserialize, Serialize};

use crate::Time;

/// Why an attempt did not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Reason {
    /// Nothing was heard of the build until its lease ended: the object or the container died.
    LeaseExpired,
    /// The attempt ran past its wall time, whatever it said meanwhile.
    WallExceeded,
    /// The builder reported that it failed; its events say how.
    Errored,
    /// Someone asked it to stop.
    Cancelled,
}

/// An attempt that is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// The build.
    pub build: BuildId,
    /// Which try this is, as the queue counts: one is the first.
    pub attempt: u32,
    /// When the attempt began.
    pub started: Time,
    /// When the build is taken for crashed unless it is heard from.
    pub lease: Time,
}

/// A build that failed and is waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wait {
    /// The build.
    pub build: BuildId,
    /// The attempt that failed.
    pub attempt: u32,
    /// Why it failed.
    pub why: Reason,
    /// The first moment the object takes the build again.
    pub until: Time,
}

/// How a build ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Ending {
    /// A deploy was made.
    Succeeded,
    /// The site does not build.
    Refused,
    /// No attempt is left, or none was wanted, and the last one failed for this reason.
    Failed(Reason),
}

/// The last build that ended: the row a person reads to see what happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    /// The build.
    pub build: BuildId,
    /// The attempt it ended on.
    pub attempt: u32,
    /// When.
    pub at: Time,
    /// How.
    pub how: Ending,
}

/// What the object is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum State {
    /// Nothing has run, or nothing is waited for.
    Idle,
    /// A build is running.
    Running(Run),
    /// A build failed and waits to be tried again.
    Waiting(Wait),
    /// A build ended.
    Ended(Last),
}

/// The state and the number of the next event: what is written to the object's storage after
/// every change, and all [`crate::Machine::restore`] needs. The ring is memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// What the object is doing.
    pub state: State,
    /// The number the next event of the log gets.
    pub next: u64,
    /// The build whose events the ring held.
    pub logged: Option<BuildId>,
}
