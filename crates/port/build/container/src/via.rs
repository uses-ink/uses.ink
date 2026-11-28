//! A blob store reached through the gateway: what the builder in the container writes to, and
//! the same type over the in-process gateway for a test.

use std::error::Error;
use std::fmt;

use blob::{Blob, Chunks, Deleted, Listed, Stored, Tenant};
use model::{Bytes, Hash};

use crate::gateway::{Call, Gateway, Refusal, Reply};

/// Carries a gateway call to the gateway: over HTTP from the container, or in this process.
#[expect(async_fn_in_trait, reason = "a Durable Object's futures are not Send on Workers")]
pub trait Transport {
    /// What the carrying itself fails with.
    type Error: Error + 'static;

    /// Sends the call and returns the gateway's answer.
    async fn send(&self, call: Call) -> Result<Reply, Self::Error>;
}

impl<B: Blob> Transport for Gateway<B> {
    type Error = Refusal;

    async fn send(&self, call: Call) -> Result<Reply, Refusal> {
        self.handle(call).await
    }
}

impl<T: Transport> Transport for &T {
    type Error = T::Error;

    async fn send(&self, call: Call) -> Result<Reply, T::Error> {
        (**self).send(call).await
    }
}

/// What the gateway's blob store fails with.
#[derive(Debug)]
#[non_exhaustive]
pub enum Gap<E> {
    /// The call is not one the gateway has: the builder only writes and reads blobs.
    Forbidden {
        /// What was asked.
        asked: &'static str,
    },
    /// The gateway answered with something the call does not expect.
    Unexpected {
        /// What was asked.
        asked: &'static str,
    },
    /// The call did not get an answer.
    Carried(E),
}

impl<E> fmt::Display for Gap<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forbidden { asked } => write!(out, "the gateway has no `{asked}`: a builder writes and reads blobs"),
            Self::Unexpected { asked } => {
                write!(out, "the gateway answered `{asked}` with a reply that does not belong to it")
            }
            Self::Carried(_) => out.write_str("the call did not reach the gateway or was refused"),
        }
    }
}

impl<E: Error + 'static> Error for Gap<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Carried(source) => Some(source),
            _ => None,
        }
    }
}

/// A blob being read from the gateway: held whole, handed out once, checked against its name.
#[derive(Debug)]
pub struct Held<E> {
    hash: Hash,
    bytes: Option<Vec<u8>>,
    marker: std::marker::PhantomData<E>,
}

impl<E: Error + 'static> Chunks for Held<E> {
    type Error = Gap<E>;

    #[expect(clippy::unused_async_trait_impl, reason = "the blob is held whole: nothing to wait for")]
    async fn chunk(&mut self) -> Result<Option<Vec<u8>>, blob::Error<Gap<E>>> {
        let Some(bytes) = self.bytes.take() else { return Ok(None) };
        let found = Hash::of(&bytes);
        if found != self.hash {
            return Err(blob::Error::Corrupt { expected: self.hash, found });
        }
        Ok(Some(bytes))
    }
}

/// The blobs of the gateway's tenant, as a [`Blob`]. The tenant a call names is not sent: the
/// gateway has its own, so a builder that names another gets its own.
#[derive(Clone, Debug)]
pub struct Via<T>(pub T);

impl<T: Transport> Via<T> {
    async fn ask(&self, call: Call) -> Result<Reply, blob::Error<Gap<T::Error>>> {
        self.0.send(call).await.map_err(|source| blob::Error::Backend { source: Gap::Carried(source) })
    }
}

impl<T: Transport> Blob for Via<T> {
    type Error = Gap<T::Error>;
    type Read = Held<T::Error>;

    async fn put(
        &self,
        _: &Tenant,
        hash: Hash,
        chunks: impl IntoIterator<Item = impl AsRef<[u8]>>,
    ) -> Result<Stored, blob::Error<Self::Error>> {
        let body: Vec<u8> = chunks.into_iter().flat_map(|chunk| chunk.as_ref().to_vec()).collect();
        let size = Bytes(body.len() as u64);
        match self.ask(Call::Put { hash, body }).await? {
            Reply::Stored { created } => Ok(Stored { size, created }),
            _ => Err(blob::Error::Backend { source: Gap::Unexpected { asked: "put" } }),
        }
    }

    async fn get(&self, _: &Tenant, hash: Hash) -> Result<Option<Self::Read>, blob::Error<Self::Error>> {
        match self.ask(Call::Get(hash)).await? {
            Reply::Found(bytes) => Ok(Some(Held { hash, bytes: Some(bytes), marker: std::marker::PhantomData })),
            Reply::Missing => Ok(None),
            _ => Err(blob::Error::Backend { source: Gap::Unexpected { asked: "get" } }),
        }
    }

    async fn stat(&self, _: &Tenant, hash: Hash) -> Result<Option<Bytes>, blob::Error<Self::Error>> {
        match self.ask(Call::Head(hash)).await? {
            Reply::Size(size) => Ok(Some(size)),
            Reply::Missing => Ok(None),
            _ => Err(blob::Error::Backend { source: Gap::Unexpected { asked: "stat" } }),
        }
    }

    #[expect(clippy::unused_async_trait_impl, reason = "refused at once: the gateway has no listing")]
    async fn list(&self, _: &Tenant) -> Result<Vec<Listed>, blob::Error<Self::Error>> {
        Err(blob::Error::Backend { source: Gap::Forbidden { asked: "list" } })
    }

    #[expect(clippy::unused_async_trait_impl, reason = "refused at once: the gateway has no delete")]
    async fn delete(&self, _: &Tenant, _: Hash) -> Result<Deleted, blob::Error<Self::Error>> {
        Err(blob::Error::Backend { source: Gap::Forbidden { asked: "delete" } })
    }
}

impl<T: Transport> Transport for std::rc::Rc<T> {
    type Error = T::Error;

    async fn send(&self, call: Call) -> Result<Reply, T::Error> {
        (**self).send(call).await
    }
}
