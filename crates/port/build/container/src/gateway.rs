//! The blob gateway: what the egress handler of the Worker does with the builder's requests to
//! the host it answers for (`blobs.internal`), over any blob store.
//!
//! The builder reads and writes `/blobs/<hash>` and nothing else. The tenant is not in the
//! request: it is the gateway's, given where the container was started, so a builder cannot name
//! another site's blobs, and it never holds the store's credentials, because the gateway is the
//! one that does.

use std::error::Error;
use std::fmt;

use blob::{Blob, Chunks, Tenant};
use build::{Meter, Metered, Over, Room, Writes};
use model::{Bytes, Hash};

/// How much one request may carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes of one blob.
    pub blob: u64,
}

impl Limits {
    /// 64 MiB of one blob: a Worker holds a request in memory.
    pub const DEFAULT: Self = Self { blob: 64 << 20 };
}

/// What a gateway asks before it stores a blob: how much room the build has, and whether this
/// blob may be written (decision 0373). [`Free`] asks nothing; a [`Meter`] counts.
#[expect(async_fn_in_trait, reason = "a Durable Object's futures are not Send on Workers")]
pub trait Gate {
    /// The room the build has left, or none when it has no cap.
    async fn room(&self) -> Result<Option<Room>, Refusal>;

    /// Records the write of `blob` of `bytes` bytes, `fresh` when the store lacks it, or refuses.
    async fn admit(&self, blob: Hash, bytes: u64, fresh: bool) -> Result<(), Refusal>;
}

/// A gate with no cap: what the local builds and the tests use.
#[derive(Clone, Copy, Debug, Default)]
pub struct Free;

impl Gate for Free {
    fn room(&self) -> impl std::future::Future<Output = Result<Option<Room>, Refusal>> {
        std::future::ready(Ok(None))
    }

    fn admit(&self, _blob: Hash, _bytes: u64, _fresh: bool) -> impl std::future::Future<Output = Result<(), Refusal>> {
        std::future::ready(Ok(()))
    }
}

impl<W: Writes> Gate for Meter<W> {
    async fn room(&self) -> Result<Option<Room>, Refusal> {
        Meter::room(self).await.map(Some).map_err(|source| Refusal::Ledger(Box::new(source)))
    }

    async fn admit(&self, blob: Hash, bytes: u64, fresh: bool) -> Result<(), Refusal> {
        Meter::admit(self, blob, bytes, fresh).await.map_err(|error| match error {
            Metered::Over(over) => Refusal::Quota(over),
            Metered::Ledger(source) => Refusal::Ledger(Box::new(source)),
            _ => Refusal::Ledger("the write ledger answered something this gateway does not read".into()),
        })
    }
}

/// What the builder asks.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Call {
    /// `PUT /blobs/<hash>`: store the body as the blob.
    Put {
        /// The name, which the body must hash to.
        hash: Hash,
        /// The bytes.
        body: Vec<u8>,
    },
    /// `GET /blobs/<hash>`: read the blob.
    Get(Hash),
    /// `HEAD /blobs/<hash>`: its size.
    Head(Hash),
}

/// What the gateway answers.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reply {
    /// The blob is stored; `created` is false when it was held already.
    Stored {
        /// Whether this request made it.
        created: bool,
    },
    /// The blob's bytes.
    Found(Vec<u8>),
    /// The blob's size.
    Size(Bytes),
    /// No such blob under the tenant.
    Missing,
}

/// Why the gateway did not do what was asked.
#[derive(Debug)]
#[non_exhaustive]
pub enum Refusal {
    /// A method the gateway has no route for.
    Method {
        /// What was asked.
        asked: String,
    },
    /// A path that is not `/blobs/<hash>`, a query, or a name that is not a hash.
    Path {
        /// What was asked, cut to a length that can be shown.
        asked: String,
    },
    /// The body is over the limit.
    TooLarge {
        /// Its size.
        size: u64,
        /// The limit.
        limit: u64,
    },
    /// The bytes do not hash to the name. Nothing was stored.
    Mismatch {
        /// The name.
        expected: Hash,
        /// What the bytes hash to.
        found: Hash,
    },
    /// The write would pass the build's cap or the tenant's (decision 0373). Nothing was stored.
    Quota(Over),
    /// The store failed.
    Store(Box<dyn Error>),
    /// The write ledger failed, so the write was not admitted.
    Ledger(Box<dyn Error>),
    /// The request did not reach the gateway.
    Transport(Box<dyn Error>),
}

impl Refusal {
    /// The HTTP status of the answer: the egress handler sends it back to the builder.
    pub const fn status(&self) -> u16 {
        match self {
            Self::Method { .. } => 405,
            Self::Path { .. } => 404,
            Self::TooLarge { .. } => 413,
            Self::Mismatch { .. } => 409,
            Self::Quota(over) => over.status(),
            Self::Store(_) | Self::Ledger(_) | Self::Transport(_) => 502,
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Method { asked } => write!(out, "the gateway has no route for the method {asked}"),
            Self::Path { asked } => write!(out, "the gateway has no route at {asked}; blobs are at /blobs/<hash>"),
            Self::TooLarge { size, limit } => write!(out, "the blob is {size} bytes, past the limit of {limit}"),
            Self::Mismatch { expected, found } => write!(out, "the bytes hash to {found}, not to {expected}"),
            Self::Quota(over) => over.fmt(out),
            Self::Store(_) => out.write_str("the blob store failed"),
            Self::Ledger(_) => out.write_str("the write ledger failed"),
            Self::Transport(_) => out.write_str("the request did not reach the gateway"),
        }
    }
}

impl Error for Refusal {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Quota(source) => Some(source),
            Self::Store(source) | Self::Ledger(source) | Self::Transport(source) => Some(source.as_ref()),
            _ => None,
        }
    }
}

impl Call {
    /// The longest path shown in a refusal.
    const SHOWN: usize = 120;

    /// The call a request makes: its method, its path and its body.
    pub fn read(method: &str, path: &str, body: Vec<u8>) -> Result<Self, Refusal> {
        let shown = || path.chars().take(Self::SHOWN).collect::<String>();
        let name = path.strip_prefix("/blobs/").ok_or_else(|| Refusal::Path { asked: shown() })?;
        let hash = name.parse::<Hash>().map_err(|_| Refusal::Path { asked: shown() })?;
        match method {
            "PUT" => Ok(Self::Put { hash, body }),
            "GET" => Ok(Self::Get(hash)),
            "HEAD" => Ok(Self::Head(hash)),
            other => Err(Refusal::Method { asked: other.chars().take(Self::SHOWN).collect() }),
        }
    }
}

/// A tenant's blobs, as the builder in its container may use them. `G` is what a write asks first:
/// no cap ([`Free`]), or a [`Meter`] of the build's writes.
#[derive(Debug)]
pub struct Gateway<B, G = Free> {
    blobs: B,
    tenant: Tenant,
    limits: Limits,
    gate: G,
}

impl<B: Blob> Gateway<B> {
    /// A gateway to the blobs of `tenant`, with no cap on what is written.
    pub const fn new(blobs: B, tenant: Tenant, limits: Limits) -> Self {
        Self { blobs, tenant, limits, gate: Free }
    }
}

impl<B: Blob, G: Gate> Gateway<B, G> {
    /// A gateway to the blobs of `tenant` whose writes ask `gate` first.
    pub const fn gated(blobs: B, tenant: Tenant, limits: Limits, gate: G) -> Self {
        Self { blobs, tenant, limits, gate }
    }

    /// The most bytes one write may carry now: the limit of a blob, or the room the build has
    /// left when that is less. The egress handler cuts a body off at this as it arrives.
    pub async fn room(&self) -> Result<Room, Refusal> {
        let blob = Room { which: build::Which::Build, cap: self.limits.blob, used: 0 };
        Ok(match self.gate.room().await? {
            Some(room) if room.left() < blob.left() => room,
            _ => blob,
        })
    }

    /// The refusal of a body that was cut off at `room`: past a blob's limit, or past a cap.
    pub fn cut(&self, room: Room, size: u64) -> Refusal {
        if room.cap == self.limits.blob && room.used == 0 {
            Refusal::TooLarge { size, limit: self.limits.blob }
        } else {
            Refusal::Quota(room.over())
        }
    }

    /// The tenant it serves.
    pub const fn tenant(&self) -> &Tenant {
        &self.tenant
    }

    /// Does what the builder asked.
    pub async fn handle(&self, call: Call) -> Result<Reply, Refusal> {
        match call {
            Call::Put { hash, body } => self.put(hash, body).await,
            Call::Get(hash) => match self.blobs.get(&self.tenant, hash).await {
                Ok(Some(read)) => read.all().await.map(Reply::Found).map_err(|error| Refusal::Store(Box::new(error))),
                Ok(None) => Ok(Reply::Missing),
                Err(error) => Err(Refusal::Store(Box::new(error))),
            },
            Call::Head(hash) => match self.blobs.stat(&self.tenant, hash).await {
                Ok(Some(size)) => Ok(Reply::Size(size)),
                Ok(None) => Ok(Reply::Missing),
                Err(error) => Err(Refusal::Store(Box::new(error))),
            },
        }
    }

    async fn put(&self, hash: Hash, body: Vec<u8>) -> Result<Reply, Refusal> {
        let size = body.len() as u64;
        if size > self.limits.blob {
            return Err(Refusal::TooLarge { size, limit: self.limits.blob });
        }
        let fresh =
            self.blobs.stat(&self.tenant, hash).await.map_err(|error| Refusal::Store(Box::new(error)))?.is_none();
        self.gate.admit(hash, size, fresh).await?;
        match self.blobs.put(&self.tenant, hash, [body]).await {
            Ok(stored) => Ok(Reply::Stored { created: stored.created }),
            Err(blob::Error::Mismatch { expected, found }) => Err(Refusal::Mismatch { expected, found }),
            Err(error) => Err(Refusal::Store(Box::new(error))),
        }
    }
}
