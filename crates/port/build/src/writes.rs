//! What a builder may write through the blob gateway (decision 0373): a cap for one build and a
//! cap for a tenant over a rolling window, counted before a byte is stored.
//!
//! [`Writes`] is the ledger port: every blob a build writes is recorded with the build that wrote
//! it, so the counters are sums over rows and no second count can drift from them. The control
//! plane implements it over its rows, and queues each blob it records as pending for the blob
//! collector of 0150, so what a failed build wrote is deleted after the grace unless a deploy
//! names it. [`Meter`] is one build's view of the ledger: how much room is left, and the atomic
//! reservation of a blob.

use std::error::Error;
use std::fmt;
use std::time::Duration;

use blob::Tenant;
use model::Hash;

use crate::BuildId;

/// How much one build and one tenant may write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowance {
    /// The most bytes one build may write (`BUILD_WRITE_BYTES`).
    pub build: u64,
    /// The most bytes one tenant may write in the window (`TENANT_WRITE_BYTES`).
    pub tenant: u64,
    /// How far back the tenant's bytes are counted (`TENANT_WRITE_WINDOW`).
    pub window: Duration,
}

impl Allowance {
    /// 512 MiB a build, 2 GiB a tenant a day.
    pub const DEFAULT: Self = Self { build: 512 << 20, tenant: 2 << 30, window: Duration::from_hours(24) };
    /// The longest window: the ledger keeps its rows this long.
    pub const LONGEST: Duration = Duration::from_hours(24 * 7);

    /// This allowance, or why it cannot be.
    pub fn checked(self) -> Result<Self, Unallowed> {
        if self.build == 0 || self.tenant == 0 {
            return Err(Unallowed::Zero);
        }
        if self.window.is_zero() || self.window > Self::LONGEST {
            return Err(Unallowed::Window { longest: Self::LONGEST });
        }
        Ok(self)
    }
}

/// Why an allowance cannot be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unallowed {
    /// A cap of no bytes: no build could write.
    Zero,
    /// A window of nothing, or longer than the ledger keeps.
    Window {
        /// The longest.
        longest: Duration,
    },
}

impl fmt::Display for Unallowed {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zero => out.write_str("a write cap of no bytes lets no build write"),
            Self::Window { longest } => write!(out, "the write window is more than nothing and at most {longest:?}"),
        }
    }
}

impl Error for Unallowed {}

/// Which cap a write met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Which {
    /// The build's own.
    Build,
    /// The tenant's, over the window.
    Tenant,
}

/// A write that would go past a cap, with the numbers that say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Over {
    /// Which cap.
    pub which: Which,
    /// The cap, in bytes.
    pub cap: u64,
    /// What was counted against it before this write.
    pub used: u64,
}

impl Over {
    /// The code of the catalog.
    pub const CODE: &'static str = "build.gateway.quota";
    /// The tag of the event the refusal is in the build's log as.
    pub const TAG: &'static str = "gateway-quota";

    /// The HTTP status: `413` for the build's own cap, which a retry of the same build meets
    /// again, and `429` for the tenant's window, which a later retry may not.
    pub const fn status(&self) -> u16 {
        match self.which {
            Which::Build => 413,
            Which::Tenant => 429,
        }
    }

    /// What is over, in a sentence.
    pub fn reason(&self) -> String {
        let whose = match self.which {
            Which::Build => "this build has",
            Which::Tenant => "the site's builds have",
        };
        format!("{whose} written {} of the {} bytes allowed", self.used, self.cap)
    }

    /// What to do, which every answer carries.
    pub const fn fix(&self) -> &'static str {
        match self.which {
            Which::Build => "write less in one build, or ask the operator to raise BUILD_WRITE_BYTES",
            Which::Tenant => "wait for the window to pass, or ask the operator to raise TENANT_WRITE_BYTES",
        }
    }

    /// The fields of the event in the build's log.
    pub fn fields(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut fields = serde_json::Map::new();
        fields.insert("code".to_owned(), Self::CODE.into());
        fields.insert("reason".to_owned(), self.reason().into());
        fields.insert("fix".to_owned(), self.fix().into());
        fields.insert("cap".to_owned(), self.cap.into());
        fields.insert("used".to_owned(), self.used.into());
        fields
    }

    /// The body of the answer: the API's problem shape, as JSON.
    pub fn body(&self) -> Vec<u8> {
        let problem = serde_json::json!({
            "problem": Self::CODE,
            "message": self.reason(),
            "causes": [],
            "fields": { "reason": self.reason(), "fix": self.fix() },
        });
        serde_json::to_vec(&problem).unwrap_or_default()
    }
}

impl fmt::Display for Over {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}: {}", Self::CODE, self.reason())
    }
}

impl Error for Over {}

/// What is counted against a build and its tenant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tally {
    /// Bytes the build has written.
    pub build: u64,
    /// Bytes the tenant's builds have written in the window.
    pub tenant: u64,
}

/// A blob a build is about to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reserving {
    /// The build.
    pub build: BuildId,
    /// The blob.
    pub blob: Hash,
    /// Its size.
    pub bytes: u64,
    /// Whether the store lacks it, so a build that fails leaves it to the collector.
    pub fresh: bool,
}

/// The ledger of what builds wrote through the gateway. Futures are not required to be `Send`.
#[expect(async_fn_in_trait, reason = "a Durable Object's futures are not Send on Workers")]
pub trait Writes {
    /// The ledger's own error.
    type Error: Error + 'static;

    /// What `build` and `tenant` have written, the tenant's since `since` (unix milliseconds).
    async fn tally(&self, build: BuildId, tenant: &Tenant, since: u64) -> Result<Tally, Self::Error>;

    /// Records `reserving` at `stamp`'s time (unix milliseconds) when it keeps both under their `stamp`'s caps,
    /// atomically: the check and the row are one statement, so concurrent writes cannot both pass.
    /// A `fresh` blob is queued as pending for the collector in the same step. False when a cap
    /// would be passed, and nothing is recorded.
    async fn reserve(
        &self,
        reserving: Reserving,
        tenant: &Tenant,
        stamp: (u64, Allowance),
    ) -> Result<bool, Self::Error>;
}

impl<T: Writes> Writes for &T {
    type Error = T::Error;

    async fn tally(&self, build: BuildId, tenant: &Tenant, since: u64) -> Result<Tally, Self::Error> {
        (**self).tally(build, tenant, since).await
    }

    async fn reserve(
        &self,
        reserving: Reserving,
        tenant: &Tenant,
        stamp: (u64, Allowance),
    ) -> Result<bool, Self::Error> {
        (**self).reserve(reserving, tenant, stamp).await
    }
}

/// Why a write was not admitted.
#[derive(Debug)]
#[non_exhaustive]
pub enum Metered<E> {
    /// A cap would be passed.
    Over(Over),
    /// The ledger failed.
    Ledger(E),
}

impl<E> fmt::Display for Metered<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Over(over) => over.fmt(out),
            Self::Ledger(_) => out.write_str("the write ledger failed"),
        }
    }
}

impl<E: Error + 'static> Error for Metered<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Over(source) => Some(source),
            Self::Ledger(source) => Some(source),
        }
    }
}

/// The room one build has left: the tighter of its two caps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Which cap is the tighter.
    pub which: Which,
    /// That cap.
    pub cap: u64,
    /// What is counted against it.
    pub used: u64,
}

impl Room {
    /// How many more bytes it may write.
    pub const fn left(&self) -> u64 {
        self.cap.saturating_sub(self.used)
    }

    /// What a write that does not fit is over.
    pub const fn over(&self) -> Over {
        Over { which: self.which, cap: self.cap, used: self.used }
    }
}

/// One build's view of the ledger, at one moment: the gateway of a request makes one.
#[derive(Debug)]
pub struct Meter<W> {
    writes: W,
    allowance: Allowance,
    scope: (BuildId, Tenant),
    now: u64,
}

impl<W: Writes> Meter<W> {
    /// A meter of `build` of `tenant` over `writes` at `now` (unix milliseconds).
    pub const fn new(writes: W, allowance: Allowance, scope: (BuildId, Tenant), now: u64) -> Self {
        Self { writes, allowance, scope, now }
    }

    /// The start of the tenant's window.
    fn since(&self) -> u64 {
        let window = u64::try_from(self.allowance.window.as_millis()).unwrap_or(u64::MAX);
        self.now.saturating_sub(window)
    }

    /// The room the build has left, so a body can be cut off as it arrives and never held whole
    /// when it would not be stored.
    pub async fn room(&self) -> Result<Room, W::Error> {
        let (build, tenant) = &self.scope;
        let tally = self.writes.tally(*build, tenant, self.since()).await?;
        let by_build = Room { which: Which::Build, cap: self.allowance.build, used: tally.build };
        let by_tenant = Room { which: Which::Tenant, cap: self.allowance.tenant, used: tally.tenant };
        Ok(if by_tenant.left() < by_build.left() { by_tenant } else { by_build })
    }

    /// Records the write of the blob `blob` of `bytes` bytes (`fresh` when the store lacks it), or
    /// says which cap it would pass.
    pub async fn admit(&self, blob: Hash, bytes: u64, fresh: bool) -> Result<(), Metered<W::Error>> {
        let reserving = Reserving { build: self.scope.0, blob, bytes, fresh };
        let stamp = (self.now, self.allowance);
        if self.writes.reserve(reserving, &self.scope.1, stamp).await.map_err(Metered::Ledger)? {
            return Ok(());
        }
        let room = self.room().await.map_err(Metered::Ledger)?;
        Err(Metered::Over(room.over()))
    }
}
