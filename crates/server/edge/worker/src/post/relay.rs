//! The relay call.

use std::fmt;

use mail_cf::{Request as Outgoing, Transport};
use serde_json::json;
use worker::{Fetch, Headers, Method, Request, RequestInit};

/// Why the relay did not take a message. It holds neither the message nor the address.
#[derive(Debug)]
#[non_exhaustive]
pub enum Undelivered {
    /// The call did not complete.
    Call(worker::Error),
    /// The relay answered with a status that is not a success.
    Refused {
        /// The status.
        status: u16,
    },
}

impl fmt::Display for Undelivered {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Call(_) => out.write_str("the mail relay could not be called"),
            Self::Refused { status } => write!(out, "the mail relay answered {status}"),
        }
    }
}

impl std::error::Error for Undelivered {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Call(source) => Some(source),
            Self::Refused { .. } => None,
        }
    }
}

/// A transport that posts each message as JSON to one address.
#[derive(Debug)]
pub struct Relay {
    url: String,
    token: Option<String>,
}

impl Relay {
    /// A relay at `url`, with `token` as its bearer credential when it has one.
    pub const fn new(url: String, token: Option<String>) -> Self {
        Self { url, token }
    }

    async fn post(&self, request: &Outgoing) -> worker::Result<u16> {
        let body = json!({
            "from": request.from.as_str(),
            "to": request.to.as_str(),
            "subject": request.subject,
            "text": request.text,
        });
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        if let Some(token) = &self.token {
            headers.set("authorization", &format!("Bearer {token}"))?;
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_headers(headers).with_body(Some(body.to_string().into()));
        let response = Fetch::Request(Request::new_with_init(&self.url, &init)?).send().await?;
        Ok(response.status_code())
    }
}

impl Transport for Relay {
    type Error = Undelivered;

    async fn deliver(&self, request: &Outgoing) -> Result<(), Undelivered> {
        match self.post(request).await {
            Ok(status) if (200..300).contains(&status) => Ok(()),
            Ok(status) => Err(Undelivered::Refused { status }),
            Err(source) => Err(Undelivered::Call(source)),
        }
    }
}
