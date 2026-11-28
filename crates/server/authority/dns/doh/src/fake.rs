//! An asker that answers from a table, for tests.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;

use authority_dns::Host;

use crate::Asker;

/// The fake was asked a question it had no answer for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The URL that was asked.
    pub url: String,
}

impl fmt::Display for Refused {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "the fake DNS-over-HTTPS server has no answer for {}", self.url)
    }
}

impl std::error::Error for Refused {}

/// An [`Asker`] with the JSON answers that were put in it, by the host they are for.
#[derive(Debug, Default)]
pub struct Fake {
    answers: RefCell<BTreeMap<String, String>>,
    asked: RefCell<Vec<String>>,
}

impl Fake {
    /// An asker with no answers: every question is refused.
    pub fn new() -> Self {
        Self::default()
    }

    /// Answers the questions about `host` with `body`.
    pub fn answer(&self, host: &Host, body: impl Into<String>) {
        self.answers.borrow_mut().insert(format!("name={}&", host.as_str()), body.into());
    }

    /// The URLs asked so far, in order.
    pub fn asked(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }
}

impl Asker for Fake {
    type Error = Refused;

    fn get(&self, url: &str, _accept: &str) -> impl Future<Output = Result<String, Refused>> {
        self.asked.borrow_mut().push(url.to_owned());
        let answers = self.answers.borrow();
        std::future::ready(
            answers
                .iter()
                .find(|(key, _)| url.contains(key.as_str()))
                .map(|(_, body)| body.clone())
                .ok_or_else(|| Refused { url: url.to_owned() }),
        )
    }
}
