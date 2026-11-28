//! The mail of the Worker (decision 0270): the courier that empties the door's outbox after the
//! answer is sent, over the relay the operator names.
//!
//! The Worker holds no mail server. [`Relay`] is the one [`mail_cf::Transport`] it has: one JSON
//! message a call (`from`, `to`, `subject`, `text`) to `MAIL_URL`, with `MAIL_TOKEN` as a bearer
//! credential when one is set. Which provider answers is the operator's (`docs/hosted.md` HQ9).

mod relay;
mod telling;

use edge_api::{Courier, Outbox};
use mail_cf::Cf;

use crate::api::Mailing;
use crate::platform::Platform;

pub use relay::{Relay, Undelivered};
pub use telling::Telling;

/// The courier of one isolate: it sends what the door put in the outbox, and says what happened.
#[derive(Debug)]
pub struct Post {
    courier: Courier<Cf<Relay>, Platform>,
    outbox: Outbox,
}

impl Post {
    /// How long the courier would rest on a clock that is not the Worker's: it never rests here,
    /// a step is one pass over the outbox.
    const REST: std::time::Duration = std::time::Duration::from_secs(1);

    /// A courier for `outbox`, sending through the relay `mailing` names.
    pub fn new(mailing: &Mailing, outbox: Outbox) -> Self {
        let relay = Relay::new(mailing.url().to_owned(), mailing.token().map(str::to_owned));
        let mailer = Cf::new(mailing.from().clone(), relay);
        Self { courier: Courier::new(outbox.clone(), mailer, Platform, Self::REST), outbox }
    }

    /// Whether a message waits.
    pub fn waiting(&self) -> bool {
        !self.outbox.is_empty()
    }

    /// Sends everything that waits, and says what happened. It is what a request hands to
    /// `waitUntil`, so the answer does not wait for the provider.
    pub async fn deliver(&self) -> usize {
        self.courier.step(&Telling).await
    }
}
