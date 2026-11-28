//! What only a Worker has: its clock and randomness, the courier that posts mail after an answer,
//! and the call that asks a DNS-over-HTTPS server.

mod fetched;
mod platform;
mod post;

pub use fetched::{Fetched, Unfetched};
pub use platform::Platform;
pub use post::{Post, Relay, Telling, Undelivered};
