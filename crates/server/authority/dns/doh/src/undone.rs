//! Why a lookup got no answer.

use std::fmt;

/// A lookup that did not get an answer. Not a name with no records: that is an empty list.
#[derive(Debug)]
#[non_exhaustive]
pub enum Undone<E> {
    /// The call to the server failed.
    Asked(E),
    /// The server's answer is not the JSON of a reply.
    Unread(serde_json::Error),
    /// The server answered with a response code that is no answer: it failed or refused.
    Refused {
        /// The DNS response code.
        rcode: u16,
    },
}

impl<E> fmt::Display for Undone<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asked(_) => out.write_str("the DNS-over-HTTPS server could not be asked"),
            Self::Unread(_) => out.write_str("the DNS-over-HTTPS server's answer is not a DNS reply in JSON"),
            Self::Refused { rcode } => write!(out, "the DNS-over-HTTPS server answered with the response code {rcode}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for Undone<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Asked(source) => Some(source),
            Self::Unread(source) => Some(source),
            Self::Refused { .. } => None,
        }
    }
}
