//! A container that is this process: the [`container::Containers`] port without Cloudflare, for
//! the conformance suite and for tests of the adapter's failures.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use blob::Blob;
use build_container::wire::{Done, Frame, Job};
use build_container::{Body, Containers, Gateway, GatewayLimits, Spec, Via};
use model::Hash;

use crate::contained::Runner;

/// How the fake builder behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// It builds and says so.
    Honest,
    /// It says its events, then never says how it ended: a build that hangs.
    Hangs,
    /// It builds, then says its manifest is a blob it never stored.
    Lies,
    /// It builds, then deletes one blob of the deploy and says all is well.
    Drops,
    /// It says it stored a manifest that is a blob of something else.
    Muddles,
}

/// The answer, in the pieces the fake cuts it into.
#[derive(Debug)]
pub struct Answer {
    chunks: VecDeque<Vec<u8>>,
    hangs: bool,
}

impl Body for Answer {
    type Error = NotStarted;

    async fn chunk(&mut self) -> Result<Option<Vec<u8>>, NotStarted> {
        match self.chunks.pop_front() {
            Some(chunk) => Ok(Some(chunk)),
            None if self.hangs => std::future::pending().await,
            None => Ok(None),
        }
    }
}

/// A [`Containers`] that runs the builder in this process, over the store `open` gives a handle
/// on, through the gateway.
pub struct Fake<B, F> {
    open: F,
    mode: Mode,
    piece: usize,
    gateway: RefCell<Option<Rc<Gateway<B>>>>,
    stops: Cell<u32>,
}

impl<B, F> std::fmt::Debug for Fake<B, F> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Fake").field("mode", &self.mode).field("piece", &self.piece).finish_non_exhaustive()
    }
}

impl<B: Blob, F: Fn() -> B> Fake<B, F> {
    /// A fake that stores in the blobs `open` gives a handle on, and cuts its answer into pieces
    /// of `piece` bytes.
    pub const fn new(open: F, mode: Mode, piece: usize) -> Self {
        Self { open, mode, piece, gateway: RefCell::new(None), stops: Cell::new(0) }
    }

    /// How many times the container was stopped.
    pub fn stops(&self) -> u32 {
        self.stops.get()
    }
}

/// What the fake fails with: a call out of order, which a test of the adapter would not make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotStarted;

impl std::fmt::Display for NotStarted {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("the job was posted to a container that was not started")
    }
}

impl std::error::Error for NotStarted {}

impl<B: Blob + 'static, F: Fn() -> B> Containers for Fake<B, F> {
    type Error = NotStarted;
    type Body = Answer;

    #[expect(clippy::unused_async_trait_impl, reason = "nothing here waits")]
    async fn start(&self, spec: &Spec) -> Result<(), NotStarted> {
        let gateway = Gateway::new((self.open)(), spec.tenant.clone(), GatewayLimits::DEFAULT);
        *self.gateway.borrow_mut() = Some(Rc::new(gateway));
        Ok(())
    }

    async fn post(&self, job: Vec<u8>) -> Result<Answer, NotStarted> {
        let gateway = self.gateway.borrow().clone().ok_or(NotStarted)?;
        let mut lines: Vec<Vec<u8>> = Vec::new();
        match serde_json::from_slice::<Job>(&job) {
            Ok(job) => Runner::new(Via(gateway)).answer(&job, &mut lines).await,
            Err(error) => {
                let chain = crate::contained::Chain::of(&error).0;
                lines.push(Frame::last(&Done::Failed { chain }).unwrap_or_default());
            }
        }
        if self.mode == Mode::Hangs {
            lines.pop();
        }
        self.tamper(&mut lines).await;
        let bytes: Vec<u8> = lines.concat();
        let chunks = bytes.chunks(self.piece.max(1)).map(<[u8]>::to_vec).collect();
        Ok(Answer { chunks, hangs: self.mode == Mode::Hangs })
    }

    #[expect(clippy::unused_async_trait_impl, reason = "nothing here waits")]
    async fn stop(&self) -> Result<(), NotStarted> {
        self.stops.set(self.stops.get() + 1);
        *self.gateway.borrow_mut() = None;
        Ok(())
    }
}

impl<B: Blob, F: Fn() -> B> Fake<B, F> {
    /// Changes the last line the way the mode says a dishonest builder would.
    async fn tamper(&self, lines: &mut Vec<Vec<u8>>) {
        let Some(last) = lines.last().and_then(|line| match Frame::read(line) {
            Ok(Frame::Done(Done::Built { manifest })) => Some(manifest),
            _ => None,
        }) else {
            return;
        };
        let replaced = match self.mode {
            Mode::Lies => Some(Hash::of("a manifest nobody stored")),
            Mode::Muddles => self.muddle().await,
            Mode::Drops => {
                self.drop_one(last).await;
                None
            }
            Mode::Honest | Mode::Hangs => None,
        };
        if let Some(manifest) = replaced {
            lines.pop();
            lines.push(Frame::last(&Done::Built { manifest }).unwrap_or_default());
        }
    }

    /// Stores bytes that are no manifest and names them as the manifest.
    async fn muddle(&self) -> Option<Hash> {
        let gateway = self.gateway.borrow().clone()?;
        let bytes = b"not a manifest".to_vec();
        let hash = Hash::of(&bytes);
        gateway.handle(build_container::Call::Put { hash, body: bytes }).await.ok()?;
        Some(hash)
    }

    /// Deletes the first file blob of the deploy the manifest `manifest` names.
    async fn drop_one(&self, manifest: Hash) {
        let Some(gateway) = self.gateway.borrow().clone() else { return };
        let Ok(build_container::Reply::Found(bytes)) = gateway.handle(build_container::Call::Get(manifest)).await
        else {
            return;
        };
        let Ok(parsed) = model::Manifest::from_canonical(&bytes) else { return };
        if let Some(entry) = parsed.entries().first() {
            (self.open)().delete(gateway.tenant(), entry.blob()).await.ok();
        }
    }
}
