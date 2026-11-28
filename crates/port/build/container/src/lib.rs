//! The build port in a container (decision 0282): the Durable Object's side of a hosted build.
//!
//! [`Container`] starts a container with no internet, posts one [`wire::Job`] to the builder in
//! it, and reads the answer as lines: each event the builder says becomes an [`build::Event`]
//! (a `Relayed` one, until the model reads back), and the last line says how it ended. What the
//! builder stored is never taken on its word: the adapter reads the manifest and every blob it
//! names back from the store and checks each against its hash.
//!
//! The builder holds no credential. Its only way out is the egress handler of the Worker, which
//! answers [`Host`] names: the blob gateway ([`Gateway`], over any [`blob::Blob`] and for one
//! tenant that is not the builder's to name) and, for a git source, the forge hosts, to which the
//! handler adds the credential the builder never sees. The transport to the container is the
//! [`Containers`] port: Cloudflare Containers hosted, and a fake in `build/process` for the
//! conformance suite.

mod adapter;
mod containers;
mod error;
mod gateway;
mod host;
mod lines;
mod reach;
mod via;
pub mod wire;

pub use adapter::{Container, Limits, Settings};
pub use containers::{Body, Containers, Spec};
pub use error::Error;
pub use gateway::{Call, Free, Gate, Gateway, Limits as GatewayLimits, Refusal, Reply};
pub use host::{Host, HostError};
pub use lines::{Lines, TooLong};
pub use reach::{Answered, Ask, Credential, Forge, Forwarded, Forwarding, Refused, Repo, RepoError, Smart, Upstream};
pub use via::{Gap, Held, Transport, Via};
