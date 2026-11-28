//! The name of a host a container may reach.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A DNS name in lower case: letters, digits, hyphens and dots, labels that start and end with a
/// letter or digit.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Host(String);

impl Host {
    /// The most characters a name has.
    pub const MAX: usize = 253;

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Host {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

impl From<Host> for String {
    fn from(host: Host) -> Self {
        host.0
    }
}

impl TryFrom<String> for Host {
    type Error = HostError;

    fn try_from(text: String) -> Result<Self, HostError> {
        text.parse()
    }
}

/// Text that is no host name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HostError {
    /// Empty, or longer than [`Host::MAX`].
    Length {
        /// How long it is.
        found: usize,
    },
    /// A character a name does not have, or a label that starts or ends with a hyphen or is
    /// empty, at this byte offset.
    Character {
        /// The byte offset.
        at: usize,
    },
}

impl fmt::Display for HostError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length { found } => write!(out, "a host name has 1 to {} characters, not {found}", Host::MAX),
            Self::Character { at } => write!(out, "byte {at} of the host name is not part of a lower-case name"),
        }
    }
}

impl std::error::Error for HostError {}

impl FromStr for Host {
    type Err = HostError;

    fn from_str(text: &str) -> Result<Self, HostError> {
        if text.is_empty() || text.len() > Self::MAX {
            return Err(HostError::Length { found: text.len() });
        }
        let mut at = 0;
        for label in text.split('.') {
            if label.is_empty() || label.starts_with('-') || label.ends_with('-') {
                return Err(HostError::Character { at });
            }
            let odd = |byte: u8| !(byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
            if let Some(found) = label.bytes().position(odd) {
                return Err(HostError::Character { at: at + found });
            }
            at += label.len() + 1;
        }
        Ok(Self(text.to_owned()))
    }
}
