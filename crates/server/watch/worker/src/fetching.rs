//! The Worker's fetch.

use std::fmt;

use futures_util::StreamExt as _;
use worker::{Fetch as Outbound, Headers, Method, Request, RequestInit, RequestRedirect, Response};

use crate::{Fetch, Get, Reply};

/// The platform's fetch failed: no answer, or a body that could not be read.
#[derive(Debug)]
pub struct Failed {
    /// What the platform said.
    pub source: worker::Error,
}

impl fmt::Display for Failed {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("the platform's fetch failed")
    }
}

impl std::error::Error for Failed {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// `fetch` as a Worker has it: redirects are followed, and the login goes in `Authorization`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fetching;

impl Fetching {
    /// What the request says it is.
    const AGENT: &'static str = "uses-ink-watch";

    async fn call(get: &Get) -> worker::Result<Reply> {
        let headers = Headers::new();
        headers.set("User-Agent", Self::AGENT)?;
        if let Some(basic) = &get.basic {
            headers.set("Authorization", basic.value())?;
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Get).with_headers(headers).with_redirect(RequestRedirect::Manual);
        let mut response = Outbound::Request(Request::new_with_init(&get.url, &init)?).send().await?;
        Ok(Reply { status: response.status_code(), body: Self::read(&mut response, get.most).await? })
    }

    /// The body up to one byte past `most`: what is longer is not held, and the caller refuses it.
    async fn read(response: &mut Response, most: usize) -> worker::Result<Vec<u8>> {
        let mut body = Vec::new();
        let mut stream = response.stream()?;
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk?);
            if body.len() > most {
                body.truncate(most.saturating_add(1));
                break;
            }
        }
        Ok(body)
    }
}

impl Fetch for Fetching {
    type Error = Failed;

    async fn get(&self, get: &Get) -> Result<Reply, Failed> {
        Self::call(get).await.map_err(|source| Failed { source })
    }
}
