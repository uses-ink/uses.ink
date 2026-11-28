//! What crosses between the consumers, the object and its readers.

use build::BuildId;
use edge_object_build::{Ending, Reaped, Refused, Started};
use serde::{Deserialize, Serialize};

/// A delivery handed to the handle's object: the queue's own numbers, so the attempts counted are
/// the queue's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Begin {
    /// The build the delivery is for.
    pub build: BuildId,
    /// The delivery's id in the queue.
    pub delivery: u64,
    /// How many times it was handed out, this time included.
    pub attempt: u32,
}

/// What the object held on to so it can work, or give up, the delivery after it was rebuilt.
pub type Held = Begin;

/// What the object answers a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Taken {
    /// The attempt is taken and will run.
    Accepted {
        /// An attempt of another build that had gone silent, found dead and ended: its delivery is
        /// to be given up.
        reaped: Option<Reaped>,
    },
    /// This very attempt runs already.
    Again,
    /// Another build of the handle runs: keep the delivery for this many milliseconds more.
    Busy {
        /// The earliest it can be gone, in unix milliseconds.
        until: u64,
    },
    /// This build failed and is waited for until then, in unix milliseconds.
    Waiting {
        /// The moment.
        until: u64,
    },
    /// The build ended already.
    Ended {
        /// How.
        how: Ending,
    },
    /// The delivery was tried as many times as a build may be.
    Exhausted {
        /// Its attempt.
        attempt: u32,
    },
    /// An attempt is counted from one.
    Uncounted,
}

impl From<Result<Started, Refused>> for Taken {
    fn from(asked: Result<Started, Refused>) -> Self {
        match asked {
            Ok(Started::Fresh { reaped, .. }) => Self::Accepted { reaped },
            // `Again`, and whatever a later version of the machine adds that is not a new attempt
            Ok(_) => Self::Again,
            Err(Refused::Busy { until, .. }) => Self::Busy { until: until.0 },
            Err(Refused::Waiting { until }) => Self::Waiting { until: until.0 },
            Err(Refused::Ended { how }) => Self::Ended { how },
            Err(Refused::Exhausted { attempt }) => Self::Exhausted { attempt },
            Err(_) => Self::Uncounted,
        }
    }
}

/// What a read of the live log found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Log {
    /// Events from the cursor on, as the NDJSON the stored log is.
    Lines {
        /// One JSON object a line.
        body: Vec<u8>,
        /// Where to read next.
        next: u64,
        /// Whether the build is over and this reaches its end.
        ended: bool,
    },
    /// Events were pushed out of the ring before they were read.
    Cut {
        /// What was asked for.
        asked: u64,
        /// The first still kept.
        oldest: u64,
    },
    /// This object has no live log of the build: read the stored one.
    Absent,
}
