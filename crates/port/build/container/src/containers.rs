//! The port to a container, in the shape of Cloudflare Containers: start it with the hosts its
//! traffic may reach, ask it for the builder's answer as a stream, stop it.

use blob::Tenant;
use build::BuildId;

use crate::{Host, Repo};

/// What a container is started with. The builder holds no credential and no bucket name: the
/// hosts below are answered by the egress handler of the Worker, which holds both, and the
/// tenant is in the handler's props, never in anything the builder can write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    /// The build, which the handler's props name for its log.
    pub build: BuildId,
    /// Whose blobs the gateway reads and writes.
    pub tenant: Tenant,
    /// The name the builder reaches the blob gateway at.
    pub gateway: Host,
    /// The forge hosts the handler forwards, attaching their credential: the host of `repo`, when
    /// the operator lists it, and no other.
    pub forges: Vec<Host>,
    /// The one repository the build reads, when its source is a git repository. The handler
    /// forwards the two requests of a fetch of it and refuses every other path (decision 0372).
    pub repo: Option<Repo>,
}

/// An answer that arrives in chunks.
#[expect(async_fn_in_trait, reason = "a Durable Object's futures are not Send on Workers")]
pub trait Body {
    /// The transport's own error.
    type Error: std::error::Error + 'static;

    /// The next chunk, or none at the end.
    async fn chunk(&mut self) -> Result<Option<Vec<u8>>, Self::Error>;
}

/// A container the host can start, ask and stop. Futures are not required to be `Send`.
#[expect(async_fn_in_trait, reason = "a Durable Object's futures are not Send on Workers")]
pub trait Containers {
    /// The transport's own error.
    type Error: std::error::Error + 'static;
    /// The answer being read.
    type Body: Body<Error = Self::Error>;

    /// Starts the container with no internet: only the hosts of `spec` are reachable, through the
    /// egress handler. A container already running is left as it is.
    async fn start(&self, spec: &Spec) -> Result<(), Self::Error>;

    /// Posts the job to the builder's port and returns its answer as it arrives.
    async fn post(&self, job: Vec<u8>) -> Result<Self::Body, Self::Error>;

    /// Stops the container, whatever it is doing.
    async fn stop(&self) -> Result<(), Self::Error>;
}
