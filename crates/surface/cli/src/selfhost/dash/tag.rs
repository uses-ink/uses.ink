//! The tag of a file the dashboard serves: what the browser asks after before it reuses its copy.

use edge_api::{Header, Reply, Request, Status};

/// The tag of an asset: a hash of the bytes the process serves now, so it changes when `ink`
/// does and at no other time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Tag(String);

impl Tag {
    /// The tag of `asset`.
    pub(super) fn of(asset: web::Asset) -> Self {
        let hex: String = model::Hash::of(asset.bytes()).to_string().chars().take(32).collect();
        Self(format!("\"{hex}\""))
    }

    /// The headers every answer about the asset carries: the tag, and that a copy is kept but
    /// asked after, so a changed file is never served from a day-old copy.
    pub(super) fn headers(&self) -> [Header; 2] {
        [
            Header { name: "etag", value: self.0.clone() },
            Header { name: "cache-control", value: "public, no-cache".to_owned() },
        ]
    }

    /// Whether the request holds a copy with this tag: `If-None-Match` names it, weakly or not, or
    /// is `*`.
    pub(super) fn held_by(&self, request: &Request) -> bool {
        request
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("if-none-match"))
            .flat_map(|(_, value)| value.split(','))
            .map(str::trim)
            .any(|held| held == "*" || held.strip_prefix("W/").unwrap_or(held) == self.0)
    }

    /// The answer to a request that holds the current copy: no body.
    pub(super) fn unchanged(&self) -> Reply {
        let mut reply = Reply::empty(Status::NotModified);
        reply.headers = self.headers().into();
        reply
    }
}
