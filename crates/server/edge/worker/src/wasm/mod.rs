//! What only a Worker has: its clock and randomness, and the courier that posts mail after an
//! answer.

mod platform;
mod post;

pub use platform::Platform;
pub use post::{Post, Relay, Telling, Undelivered};
