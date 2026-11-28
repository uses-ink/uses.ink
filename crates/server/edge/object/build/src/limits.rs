//! What bounds the machine, each a setting.

use std::fmt;
use std::time::Duration;

/// How long a delivery waits before it is tried again: doubles with each attempt up to a cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backoff {
    /// The wait after the first attempt.
    pub base: Duration,
    /// The longest wait.
    pub cap: Duration,
}

impl Backoff {
    /// The wait after the attempt numbered `attempt` (one is the first) failed.
    pub fn after(&self, attempt: u32) -> Duration {
        let doublings = attempt.saturating_sub(1).min(31);
        self.base.saturating_mul(1_u32 << doublings).min(self.cap)
    }
}

/// The bounds of one handle's builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// How long a build may be silent before it is taken for crashed: every event renews it.
    pub lease: Duration,
    /// How long one attempt may take altogether, whatever it says.
    pub wall: Duration,
    /// How many times a build is tried: the queue's own bound, so the two never disagree.
    pub attempts: u32,
    /// The wait between attempts.
    pub backoff: Backoff,
    /// How many events of the live log are kept.
    pub ring: usize,
    /// The most events one read of the log returns.
    pub page: usize,
}

/// A limit that cannot be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitError {
    /// The lease is no time.
    Lease,
    /// The wall time is less than a lease.
    Wall,
    /// No attempts.
    Attempts,
    /// The ring or the page holds nothing.
    Room,
}

impl fmt::Display for LimitError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Lease => "the lease is longer than no time",
            Self::Wall => "the wall time is at least one lease",
            Self::Attempts => "a build is tried at least once",
            Self::Room => "the ring and the page each hold at least one event",
        })
    }
}

impl std::error::Error for LimitError {}

impl Limits {
    /// A lease of two minutes, a wall time of fifteen, three attempts after 30 seconds doubling
    /// to ten minutes, a ring of 4096 events read 256 at a time.
    pub const DEFAULT: Self = Self {
        lease: Duration::from_mins(2),
        wall: Duration::from_mins(15),
        attempts: 3,
        backoff: Backoff { base: Duration::from_secs(30), cap: Duration::from_mins(10) },
        ring: 4096,
        page: 256,
    };

    /// These limits, or the one that cannot be.
    pub fn checked(self) -> Result<Self, LimitError> {
        if self.lease.is_zero() {
            return Err(LimitError::Lease);
        }
        if self.wall < self.lease {
            return Err(LimitError::Wall);
        }
        if self.attempts == 0 {
            return Err(LimitError::Attempts);
        }
        if self.ring == 0 || self.page == 0 {
            return Err(LimitError::Room);
        }
        Ok(self)
    }
}
