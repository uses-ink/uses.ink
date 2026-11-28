//! Time as the machine reads it: told, never looked up.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A moment, in unix milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Time(pub u64);

impl Time {
    /// This moment and `length` later, at most the end of time.
    #[must_use]
    pub fn after(self, length: Duration) -> Self {
        Self(self.0.saturating_add(u64::try_from(length.as_millis()).unwrap_or(u64::MAX)))
    }

    /// How long from `earlier` to this moment, nothing when `earlier` is not earlier.
    pub fn since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }

    /// The earlier of two moments.
    #[must_use]
    pub fn first(self, other: Self) -> Self {
        Self(self.0.min(other.0))
    }
}
