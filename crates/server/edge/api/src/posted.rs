//! The three requests a dashboard page makes to send a folder (decision 0330).
//!
//! They are the dashboard's, not the API's: a person's session sends them, from the page's own
//! origin, and the API host reads no cookie. Each is a `POST` below `/{handle}/upload`: the
//! script's tree, the script's batch of blobs, and the plain form's zip archive.

use control::Handle;

use crate::limits::Limits;
use crate::reply::Method;

/// A request that sends a folder to the site of a handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Posted {
    /// `POST /{handle}/upload/tree`: a `uses.tree/v1` document, as `POST /v1/sites/{site}/source`.
    Tree(Handle),
    /// `POST /{handle}/upload/blobs`: a tar archive of blobs named by hash, as `PUT` of the same.
    Blobs(Handle),
    /// `POST /{handle}/upload`: a form with one zip archive of the whole folder.
    Zip(Handle),
}

impl Posted {
    /// What a form adds to its file: boundaries and headers.
    pub const ENVELOPE: u64 = 4096;

    /// The request `method` of `path` is, when it is one of the three.
    pub fn parse(method: Method, path: &str) -> Option<Self> {
        if method != Method::Post {
            return None;
        }
        let mut parts = path.trim_matches('/').split('/');
        let handle: Handle = parts.next()?.parse().ok()?;
        match (parts.next()?, parts.next(), parts.next()) {
            ("upload", None, None) => Some(Self::Zip(handle)),
            ("upload", Some("tree"), None) => Some(Self::Tree(handle)),
            ("upload", Some("blobs"), None) => Some(Self::Blobs(handle)),
            _ => None,
        }
    }

    /// The site's handle.
    pub const fn handle(&self) -> &Handle {
        match self {
            Self::Tree(handle) | Self::Blobs(handle) | Self::Zip(handle) => handle,
        }
    }

    /// How many body bytes it may send under `limits`: the same as the API's route it stands for.
    pub const fn budget(&self, limits: &Limits) -> u64 {
        match self {
            Self::Tree(_) => limits.tree,
            Self::Blobs(_) => limits.part,
            Self::Zip(_) => limits.part.saturating_add(Self::ENVELOPE),
        }
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::unwrap_used, reason = "tests stop at the first surprise")]

    use super::*;

    #[test]
    fn three_posts_below_upload_are_the_routes() {
        let handle: Handle = "diary".parse().unwrap();
        assert_eq!(Posted::parse(Method::Post, "/diary/upload"), Some(Posted::Zip(handle.clone())));
        assert_eq!(Posted::parse(Method::Post, "/diary/upload/tree"), Some(Posted::Tree(handle.clone())));
        assert_eq!(Posted::parse(Method::Post, "/diary/upload/blobs"), Some(Posted::Blobs(handle)));
    }

    #[test]
    fn nothing_else_is_one() {
        for (method, path) in [
            (Method::Get, "/diary/upload"),
            (Method::Put, "/diary/upload/blobs"),
            (Method::Post, "/diary/upload/other"),
            (Method::Post, "/diary/upload/tree/x"),
            (Method::Post, "/diary/settings"),
            (Method::Post, "/v1/sites"),
            (Method::Post, "/"),
        ] {
            assert_eq!(Posted::parse(method, path), None, "{path}");
        }
    }

    #[test]
    fn each_has_the_budget_of_the_route_it_stands_for() {
        let limits = Limits::default();
        let handle: Handle = "diary".parse().unwrap();
        assert_eq!(Posted::Tree(handle.clone()).budget(&limits), limits.tree);
        assert_eq!(Posted::Blobs(handle.clone()).budget(&limits), limits.part);
        assert_eq!(Posted::Zip(handle).budget(&limits), limits.part + Posted::ENVELOPE);
    }
}
