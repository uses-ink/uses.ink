//! Why the direct builder failed.

use std::fmt;

use build::TreeError;
use model::{Bytes, ContentPath, Hash};

/// A build that failed, as opposed to a tree that is source: the tree is wrong, or a blob could not
/// be read. `E` is the blob store's own error.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unbuilt<E> {
    /// A blob of the tenant could not be read.
    Stored(blob::Error<E>),
    /// The tree names a blob the tenant does not hold.
    Absent {
        /// The blob.
        blob: Hash,
    },
    /// The tree's own bytes are not a tree.
    Tree(TreeError),
    /// The manifest is larger than a manifest may be.
    Large {
        /// Its size.
        size: Bytes,
        /// The limit.
        limit: u64,
    },
    /// The manifest is not JSON of the shape `ink build` writes.
    Unreadable(serde_json::Error),
    /// The manifest is that shape and is not consistent: its schema, its id, a path, a route.
    Folder(edge_folder::Error),
    /// A file the manifest lists is not in the tree.
    Missing {
        /// Where the manifest says it is.
        path: ContentPath,
    },
    /// A file the manifest lists is in the tree with other bytes than the manifest says.
    Mismatch {
        /// The file.
        path: ContentPath,
        /// The hash the manifest lists.
        listed: Hash,
        /// The hash the tree holds.
        found: Hash,
    },
}

impl<E> fmt::Display for Unbuilt<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stored(_) => out.write_str("an uploaded blob could not be read"),
            Self::Absent { blob } => write!(out, "the tree names {blob}, which the tenant does not hold"),
            Self::Tree(_) => out.write_str("the stored tree does not read"),
            Self::Large { size, limit } => {
                write!(out, "the manifest is {} bytes, over the limit of {limit}", size.count())
            }
            Self::Unreadable(_) => out.write_str("the manifest does not read"),
            Self::Folder(_) => out.write_str("the manifest does not check"),
            Self::Missing { path } => write!(out, "the manifest lists {path}, which the tree does not hold"),
            Self::Mismatch { path, listed, found } => {
                write!(out, "{path} is listed as {listed} and the tree holds {found}")
            }
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for Unbuilt<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stored(source) => Some(source),
            Self::Tree(source) => Some(source),
            Self::Unreadable(source) => Some(source),
            Self::Folder(source) => Some(source),
            Self::Absent { .. } | Self::Large { .. } | Self::Missing { .. } | Self::Mismatch { .. } => None,
        }
    }
}
