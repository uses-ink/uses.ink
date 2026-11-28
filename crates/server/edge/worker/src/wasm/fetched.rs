//! The asker of a Worker: a `GET` through `fetch`.

use std::fmt;

use authority_dns_doh::Asker;
use worker::{Fetch, Headers, Method, Request, RequestInit};

/// Why a DNS-over-HTTPS server could not be asked.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unfetched {
    /// The call did not complete, or its body did not read.
    Call(worker::Error),
    /// The server answered with a status that is not a success.
    Refused {
        /// The status.
        status: u16,
    },
}

impl fmt::Display for Unfetched {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Call(_) => out.write_str("the DNS-over-HTTPS server could not be called"),
            Self::Refused { status } => write!(out, "the DNS-over-HTTPS server answered {status}"),
        }
    }
}

impl std::error::Error for Unfetched {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Call(source) => Some(source),
            Self::Refused { .. } => None,
        }
    }
}

/// An [`Asker`] that sends each question with the Worker's `fetch`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fetched;

impl Fetched {
    async fn body(url: &str, accept: &str) -> worker::Result<(u16, String)> {
        let headers = Headers::new();
        headers.set("accept", accept)?;
        let mut init = RequestInit::new();
        init.with_method(Method::Get).with_headers(headers);
        let mut response = Fetch::Request(Request::new_with_init(url, &init)?).send().await?;
        let status = response.status_code();
        Ok((status, response.text().await?))
    }
}

impl Asker for Fetched {
    type Error = Unfetched;

    async fn get(&self, url: &str, accept: &str) -> Result<String, Unfetched> {
        match Self::body(url, accept).await {
            Ok((status, body)) if (200..300).contains(&status) => Ok(body),
            Ok((status, _)) => Err(Unfetched::Refused { status }),
            Err(source) => Err(Unfetched::Call(source)),
        }
    }
}
