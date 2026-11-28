//! The port a lookup goes through.

use std::future::Future;

/// One `GET` of a URL, answering the body of the `200` it got.
///
/// Async and not `Send`, like the other ports of the control plane. An answer that is not a `200`
/// is an error of the asker's own type, so the status is in the cause and not in a string.
pub trait Asker {
    /// What a call fails with.
    type Error: std::error::Error + 'static;

    /// Asks `url`, with `accept` as the `Accept` header.
    fn get(&self, url: &str, accept: &str) -> impl Future<Output = Result<String, Self::Error>>;
}
