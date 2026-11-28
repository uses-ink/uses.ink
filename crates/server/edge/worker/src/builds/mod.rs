//! The build object (decision 0281): the logic of the Durable Object that owns the builds of one
//! handle, behind the wire its object and the Worker's consumers use.
//!
//! The state machine is `uses-ink-edge-object-build`'s `Machine`. [`Building`] holds it behind a
//! lock and speaks in the object's own words: [`Begin`] a delivery, [`Live`] events, read the
//! log as the NDJSON the stored log is. [`Streamed`] puts a builder in front of a [`Live`], so
//! every event the builder says is in the ring as the build runs and in the settled log after.
//! The class is declared by the Worker that deploys it (`uses-ink-edge-app`), around these.

mod building;
mod direct;
mod settings;
mod streamed;
mod wire;

pub use building::{Building, Live};
pub use direct::{Direct, Pass, Unbuilt};
pub use settings::{Settings, Unset};
pub use streamed::Streamed;
pub use wire::{Begin, Held, Log, Taken};
