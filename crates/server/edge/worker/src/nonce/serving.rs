//! The object's logic.

use std::convert::Infallible;
use std::sync::{Mutex, PoisonError};

use edge_api::{Claimed, Claiming, Nonces, Released};
use edge_object_nonce::Ledger;

use super::{Act, Answer, Malformed, Told, Wire};

/// A [`Ledger`] behind the wire. It is built when the object is, with the time then: that starts
/// the quiet period (the boot rule), so an object that was evicted and rebuilt refuses what was
/// created before it was.
#[derive(Debug)]
pub struct Serving {
    ledger: Mutex<Ledger>,
}

impl Serving {
    /// A serving ledger started at `boot` (unix seconds) for a window of `window` seconds.
    pub fn new(boot: u64, window: u64) -> Self {
        Self { ledger: Mutex::new(Ledger::new(boot, window)) }
    }

    /// Answers a claim: `body` is a [`Wire`] as JSON, the result a [`Told`] as JSON.
    pub fn handle(&self, body: &[u8]) -> Result<Vec<u8>, Malformed> {
        let wire: Wire = serde_json::from_slice(body).map_err(|source| Malformed { source })?;
        let told = match wire.act {
            Act::Claim => Told::Claimed(self.answer(wire)),
            Act::Release => self.forget(wire),
        };
        serde_json::to_vec(&told).map_err(|source| Malformed { source })
    }

    fn answer(&self, wire: Wire) -> Answer {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner).claim(wire.into()).into()
    }

    fn forget(&self, wire: Wire) -> Told {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner).release(wire.into());
        Told::Released
    }
}

impl Nonces for Serving {
    type Error = Infallible;

    fn claim(&self, claiming: Claiming) -> impl std::future::Future<Output = Result<Claimed, Infallible>> {
        std::future::ready(Ok(self.answer(claiming.into()).into()))
    }

    fn release(&self, claiming: Claiming) -> impl std::future::Future<Output = Result<Released, Infallible>> {
        self.forget(Wire::releasing(claiming));
        std::future::ready(Ok(Released::Done))
    }
}
