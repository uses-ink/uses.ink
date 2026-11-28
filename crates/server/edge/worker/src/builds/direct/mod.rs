//! The builder of a Worker that has no builder (decision 0272): a tree that already is a built
//! folder is published as it is.
//!
//! `ink push` sends the files of a folder, and a builder turns them into a site. The Worker cannot
//! run the engine, which loads its plugins into a native runtime, so [`Direct`] does the one thing
//! it can do over the tenant's blobs: a tree that holds `.ink-manifest.json`, the file `ink build`
//! writes, is a built site already. Its manifest is checked as the API's intake checks one, every
//! file it lists must be a file of the tree with the hash the manifest says, and then the deploy is
//! the manifest. No byte is copied: the blobs are in the tenant's store under their hashes, because
//! the API stored them before it queued the build. A tree without a manifest is a source folder, and
//! is refused with the diagnostic `worker.build.pending`, which says what to do.

mod pass;
mod unbuilt;

use std::collections::BTreeSet;
use std::path::Path;

use blob::{Blob, Chunks, Tenant};
use build::{Build, Built, Error as Failure, Event, Events, Outcome, Request, Source, Status, Tree};
use clock::Clock;
use control::Ports;
use edge_folder::{MANIFEST, Unchecked};
use model::{Bytes, Diagnostic, Hash, Problem};

pub use pass::Pass;
pub use unbuilt::Unbuilt;

/// The error of the blob store of `P`.
type Stored<P> = <<P as Ports>::Blob as Blob>::Error;

/// A builder that publishes the built folders of uploaded trees, reading them from the blob store of
/// `ports`.
#[derive(Debug)]
pub struct Direct<P, K> {
    ports: P,
    clock: K,
}

impl<P: Ports, K: Clock> Direct<P, K> {
    /// The most a manifest may be, as the folder adapter's reads of one are bounded.
    pub const MANIFEST_LIMIT: u64 = 16 * 1024 * 1024;

    /// A builder over the blobs of `ports`, timing builds by `clock`.
    pub const fn new(ports: P, clock: K) -> Self {
        Self { ports, clock }
    }

    /// The bytes of a blob of the tenant.
    async fn bytes(&self, tenant: &Tenant, hash: Hash) -> Result<Vec<u8>, Unbuilt<Stored<P>>> {
        let held = self.ports.blob().get(tenant, hash).await.map_err(Unbuilt::Stored)?;
        let held = held.ok_or(Unbuilt::Absent { blob: hash })?;
        held.all().await.map_err(Unbuilt::Stored)
    }

    /// What a source folder is told: the builder is not here yet.
    fn pending() -> Diagnostic {
        Diagnostic::new(Problem::WorkerBuildPending {
            reason:
                "the tree holds no .ink-manifest.json, so it is source to build, and this Worker has no builder yet"
                    .to_owned(),
        })
    }

    /// Everything of a build but its first and last event.
    async fn attempt(
        &self,
        request: &Request,
        events: &mut impl Events,
    ) -> Result<Outcome, Failure<Unbuilt<Stored<P>>>> {
        let Source::Bundle(hash) = &request.source else {
            return Err(Failure::Unsupported { kind: request.source.kind() });
        };
        let backend = |source| Failure::Backend { source };
        let tree = Tree::read(&self.bytes(&request.tenant, *hash).await.map_err(backend)?)
            .map_err(|source| backend(Unbuilt::Tree(source)))?;
        let Some(manifest) = tree.files().iter().find(|leaf| leaf.path.as_str() == MANIFEST) else {
            events.event(Event::Diagnosed(Self::pending()));
            return Ok(Outcome::Refused);
        };
        if manifest.size.count() > Self::MANIFEST_LIMIT {
            let (size, limit) = (manifest.size, Self::MANIFEST_LIMIT);
            return Err(backend(Unbuilt::Large { size, limit }));
        }
        let written = self.bytes(&request.tenant, manifest.hash).await.map_err(backend)?;
        let written: Unchecked =
            serde_json::from_slice(&written).map_err(|source| backend(Unbuilt::Unreadable(source)))?;
        let checked = written.check(Path::new(MANIFEST)).map_err(|source| backend(Unbuilt::Folder(source)))?;
        let mut placed = BTreeSet::new();
        for (listed, path) in &checked.files {
            let leaf = tree.files().iter().find(|leaf| leaf.path == *path);
            let leaf = leaf.ok_or_else(|| backend(Unbuilt::Missing { path: path.clone() }))?;
            if leaf.hash != *listed {
                let (path, found) = (path.clone(), leaf.hash);
                return Err(backend(Unbuilt::Mismatch { path, listed: *listed, found }));
            }
            placed.insert(*listed);
        }
        if let Some(entry) = checked.manifest.entries().iter().find(|entry| !placed.contains(&entry.blob())) {
            let route = entry.route().clone();
            return Err(backend(Unbuilt::Folder(edge_folder::Error::Unplaced { route })));
        }
        let bytes = Bytes(tree.total().count());
        events.event(Event::Rendered { files: checked.manifest.entries().len() as u64, bytes });
        Ok(Outcome::Built(Built { manifest: checked.manifest, bytes }))
    }
}

impl<P: Ports, K: Clock> Build for Direct<P, K> {
    type Error = Unbuilt<Stored<P>>;

    async fn run(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, Failure<Self::Error>> {
        let started = self.clock.now();
        events.event(Event::Started { build: request.build, trigger: request.trigger, reference: None });
        let result = self.attempt(request, events).await;
        let status = match &result {
            Ok(Outcome::Built(_)) => Status::Succeeded,
            Ok(_) => Status::Refused,
            Err(_) => Status::Failed,
        };
        let wall = std::time::Duration::try_from(self.clock.now().duration_since(started)).unwrap_or_default();
        events.event(Event::Finished { status, wall });
        result
    }
}
