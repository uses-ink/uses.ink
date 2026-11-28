//! What the build object's variables say.

use std::error::Error;
use std::fmt;
use std::time::Duration;

use build::{Allowance, Unallowed};
use edge_object_build::{Backoff, LimitError, Limits};

use crate::Vars;

/// Why the settings of the build object are not usable.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unset {
    /// A variable is not a whole number of seconds or events.
    Number {
        /// Its name.
        name: &'static str,
        /// What the parser said.
        source: std::num::ParseIntError,
    },
    /// The numbers do not make limits that can be.
    Limits(LimitError),
    /// The write caps are not usable.
    Allowance(Unallowed),
}

impl fmt::Display for Unset {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number { name, .. } => write!(out, "the variable {name} is not a whole number"),
            Self::Limits(_) => out.write_str("the build limits are not usable"),
            Self::Allowance(_) => out.write_str("the write caps of the blob gateway are not usable"),
        }
    }
}

impl Error for Unset {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Number { source, .. } => Some(source),
            Self::Limits(source) => Some(source),
            Self::Allowance(source) => Some(source),
        }
    }
}

/// The limits of a handle's builds and how long the queue is asked to hold a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The limits of the object's state machine.
    pub limits: Limits,
    /// How long a delivery is leased from the queue: a whole attempt and a margin, so the queue
    /// does not hand a running build out again.
    pub hold: Duration,
    /// How many watched sites one Cron tick polls (`WATCH_SITES`).
    pub sites: usize,
    /// How many deliveries one wake-up hands to build objects (`BUILD_BATCH`).
    pub batch: usize,
    /// What a build and a tenant may write through the blob gateway (`BUILD_WRITE_BYTES`,
    /// `TENANT_WRITE_BYTES`, `TENANT_WRITE_WINDOW`).
    pub allowance: Allowance,
}

impl Settings {
    /// What a delivery's lease is longer than the wall time by.
    pub const MARGIN: Duration = Duration::from_secs(60);
    /// The sites a tick polls unless `WATCH_SITES` says otherwise.
    pub const SITES: usize = 50;
    /// The deliveries a wake-up hands out unless `BUILD_BATCH` says otherwise.
    pub const BATCH: usize = 20;

    /// The variables, by name, all optional: `BUILD_LEASE` and `BUILD_WALL` (seconds a build may
    /// be silent, and run), `BUILD_BACKOFF` and `BUILD_BACKOFF_CAP` (seconds between attempts),
    /// `BUILD_RING` and `BUILD_PAGE` (events kept, and sent in one read of the live log), `WATCH_SITES`
    /// and `BUILD_BATCH` (sites one Cron tick polls, deliveries one wake-up hands out), and the
    /// gateway's write caps `BUILD_WRITE_BYTES`, `TENANT_WRITE_BYTES` and `TENANT_WRITE_WINDOW`
    /// (seconds), 512 MiB a build and 2 GiB a tenant a day unless they say. The
    /// number of `attempts` is the control plane's own (`Control::ATTEMPTS`), never a second count.
    pub fn read(vars: &impl Vars, attempts: u32) -> Result<Self, Unset> {
        let mut limits = Limits { attempts, ..Limits::DEFAULT };
        let seconds = |name: &'static str, into: &mut Duration| -> Result<(), Unset> {
            if let Some(text) = vars.var(name) {
                *into = Duration::from_secs(text.trim().parse().map_err(|source| Unset::Number { name, source })?);
            }
            Ok(())
        };
        seconds("BUILD_LEASE", &mut limits.lease)?;
        seconds("BUILD_WALL", &mut limits.wall)?;
        seconds("BUILD_BACKOFF", &mut limits.backoff.base)?;
        seconds("BUILD_BACKOFF_CAP", &mut limits.backoff.cap)?;
        let count = |name: &'static str, into: &mut usize| -> Result<(), Unset> {
            if let Some(text) = vars.var(name) {
                *into = text.trim().parse().map_err(|source| Unset::Number { name, source })?;
            }
            Ok(())
        };
        count("BUILD_RING", &mut limits.ring)?;
        count("BUILD_PAGE", &mut limits.page)?;
        let (mut sites, mut batch) = (Self::SITES, Self::BATCH);
        count("WATCH_SITES", &mut sites)?;
        count("BUILD_BATCH", &mut batch)?;
        let limits = Limits {
            backoff: Backoff { cap: limits.backoff.cap.max(limits.backoff.base), ..limits.backoff },
            ..limits
        };
        let limits = limits.checked().map_err(Unset::Limits)?;
        let allowance = Self::allowance(vars)?;
        Ok(Self { limits, hold: limits.wall + Self::MARGIN, sites, batch, allowance })
    }

    /// The write caps the variables say.
    fn allowance(vars: &impl Vars) -> Result<Allowance, Unset> {
        let mut allowance = Allowance::DEFAULT;
        let number = |name: &'static str, into: &mut u64| -> Result<(), Unset> {
            if let Some(text) = vars.var(name) {
                *into = text.trim().parse().map_err(|source| Unset::Number { name, source })?;
            }
            Ok(())
        };
        number("BUILD_WRITE_BYTES", &mut allowance.build)?;
        number("TENANT_WRITE_BYTES", &mut allowance.tenant)?;
        let mut window = allowance.window.as_secs();
        number("TENANT_WRITE_WINDOW", &mut window)?;
        allowance.window = Duration::from_secs(window);
        allowance.checked().map_err(Unset::Allowance)
    }
}
