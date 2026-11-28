//! The direct builder over SQLite and a directory (decision 0272): a tree that is a built folder
//! is published as it is, a source tree is refused with the diagnostic that says what to do, and a
//! manifest that does not match its tree fails the build.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests stop at the first surprise")]

extern crate uses_ink_edge_worker as edge_worker;

use std::sync::Arc;

use blob::{Blob as _, Tenant};
use blob_dir::Directory;
use build::{Build as _, BuildId, Event, Leaf, Outcome, Request, Source, Status, Tree, Trigger};
use clock::Manual;
use control::{Id, SiteKind};
use db_sqlite::Sqlite;
use edge_worker::{Direct, Migrations, Unbuilt};
use jiff::Timestamp;
use model::{Bytes, Hash, Manifest, MediaType, Route, Served};
use queue_rows::Local as Queue;
use secret_local::Local as Sealer;
use serde_json::json;

type Store = Arc<Sqlite>;
type Ports = Arc<(Store, Directory, Queue<Store>, Sealer)>;

/// A tenant's blobs, and the builder over them.
struct Rig {
    ports: Ports,
    tenant: Tenant,
    clock: &'static Manual,
    _folder: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let db: Store = Arc::new(Sqlite::memory().unwrap());
        pollster::block_on(Migrations::steps().unwrap().apply(&db)).unwrap();
        let ports: Ports = Arc::new((
            db.clone(),
            Directory::open(folder.path().join("blobs")).unwrap(),
            Queue::new(db),
            Sealer::ephemeral().unwrap(),
        ));
        let tenant = Tenant::try_from(Id::<SiteKind>::from_bytes([7; 16])).unwrap();
        let clock: &'static Manual =
            Box::leak(Box::new(Manual::new(Timestamp::from_second(1_800_000_000).unwrap(), 0)));
        Self { ports, tenant, clock, _folder: folder }
    }

    /// Stores `files` and the tree that lists them, as the API does before it queues a build, and
    /// returns the request to build it.
    fn request(&self, files: &[(&str, Vec<u8>)]) -> Request {
        let mut leaves = Vec::new();
        for (path, bytes) in files {
            let hash = Hash::of(bytes);
            pollster::block_on(self.ports.1.put(&self.tenant, hash, [bytes.as_slice()])).unwrap();
            leaves.push(Leaf { path: path.parse().unwrap(), hash, size: Bytes(bytes.len() as u64), modified: None });
        }
        let tree = Tree::of(leaves).unwrap();
        pollster::block_on(self.ports.1.put(&self.tenant, tree.hash(), [tree.bytes().as_slice()])).unwrap();
        Request {
            build: BuildId::from_bytes([1; 16]),
            tenant: self.tenant.clone(),
            trigger: Trigger::Upload,
            source: Source::Bundle(tree.hash()),
            pin: None,
            base: model::ExternalUrl::parse("https://diary.example.test".to_owned()).unwrap(),
        }
    }

    fn run(&self, request: &Request) -> (Result<Outcome, build::Error<Unbuilt<blob_dir::Error>>>, Vec<Event>) {
        let direct = Direct::new(Arc::clone(&self.ports), self.clock);
        let mut events = Vec::new();
        let result = pollster::block_on(direct.run(request, &mut events));
        (result, events)
    }
}

/// What `ink build` writes for `pages`: the files and the manifest that lists them.
fn built(pages: &[(&str, &str)], lie: bool) -> Vec<(String, Vec<u8>)> {
    let entries: Vec<Served> = pages
        .iter()
        .map(|(route, text)| Served::new(Route::parse(*route).unwrap(), Hash::of(text), MediaType::Html, vec![]))
        .collect();
    let manifest = Manifest::new(entries).unwrap();
    let files: Vec<serde_json::Value> = pages
        .iter()
        .enumerate()
        .map(|(n, (_, text))| {
            let hash = if lie { Hash::of("something else") } else { Hash::of(text) };
            json!({ "path": format!("page{n}.html"), "hash": hash })
        })
        .collect();
    let entries: Vec<serde_json::Value> = manifest
        .entries()
        .iter()
        .map(|entry| {
            json!({
                "route": entry.route(), "blob": entry.blob(), "media": entry.media(),
                "status": entry.status(), "headers": [],
            })
        })
        .collect();
    let record = json!({
        "schema": "uses.manifest/v3", "deploy": manifest.id(), "files": files,
        "manifest": { "entries": entries },
    });
    let mut all = vec![(".ink-manifest.json".to_owned(), record.to_string().into_bytes())];
    all.extend(pages.iter().enumerate().map(|(n, (_, text))| (format!("page{n}.html"), text.as_bytes().to_vec())));
    all
}

fn as_files(files: &[(String, Vec<u8>)]) -> Vec<(&str, Vec<u8>)> {
    files.iter().map(|(path, bytes)| (path.as_str(), bytes.clone())).collect()
}

#[test]
fn a_tree_that_is_a_built_folder_is_published_as_it_is() {
    let rig = Rig::new();
    let files = built(&[("/", "<h1>home</h1>"), ("/about", "<h1>about</h1>")], false);
    let (outcome, events) = rig.run(&rig.request(&as_files(&files)));
    let Ok(Outcome::Built(made)) = outcome else { panic!("{outcome:?}") };
    assert_eq!(made.manifest.entries().len(), 2);
    assert!(matches!(events.first(), Some(Event::Started { .. })), "{events:?}");
    assert!(events.iter().any(|event| matches!(event, Event::Rendered { files: 2, .. })), "{events:?}");
    assert!(matches!(events.last(), Some(Event::Finished { status: Status::Succeeded, .. })), "{events:?}");
}

#[test]
fn a_source_tree_is_refused_with_the_diagnostic_that_says_what_to_do() {
    let rig = Rig::new();
    let (outcome, events) = rig.run(&rig.request(&[("index.md", b"# a page\n".to_vec())]));
    assert!(matches!(outcome, Ok(Outcome::Refused)), "{outcome:?}");
    let said: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            Event::Diagnosed(diagnostic) => Some(serde_json::to_string(diagnostic).unwrap()),
            _ => None,
        })
        .collect();
    assert!(said.iter().any(|line| line.contains("worker.build.pending")), "{said:?}");
    assert!(matches!(events.last(), Some(Event::Finished { status: Status::Refused, .. })), "{events:?}");
}

#[test]
fn a_manifest_that_lists_other_bytes_than_the_tree_holds_fails_the_build() {
    let rig = Rig::new();
    let files = built(&[("/", "<h1>home</h1>")], true);
    let (outcome, events) = rig.run(&rig.request(&as_files(&files)));
    let Err(build::Error::Backend { source }) = outcome else { panic!("{outcome:?}") };
    assert!(matches!(source, Unbuilt::Mismatch { .. }), "{source}");
    assert!(matches!(events.last(), Some(Event::Finished { status: Status::Failed, .. })), "{events:?}");
}
