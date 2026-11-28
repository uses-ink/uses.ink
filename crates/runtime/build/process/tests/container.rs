//! The container adapter against the build port's suite, and against a container that hangs, lies
//! and drops what it built (decision 0282). The container is the fake of this crate: the real
//! pipeline over the gateway, its answer cut into pieces of seven bytes.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests stop at the first surprise")]

extern crate uses_ink_build_process as build_process;

use std::path::Path;
use std::time::Duration;

use blob::{Blob, Tenant};
use blob_dir::Directory;
use build::{Build, BuildId, Event, Leaf, Outcome, Request, Source, Tree, Trigger};
use build_conformance::Harness;
use build_container::{Container, Error, Host, Limits, Settings};
use build_process::{Fake, Mode};
use clock::Manual;
use model::{Bytes, ContentPath, ExternalUrl, Hash};

type Open = Box<dyn Fn() -> Directory>;
type Adapter = Container<Fake<Directory, Open>, Manual, Directory>;

/// The tenants the suite builds under.
const TENANTS: [&str; 2] = ["site-a", "site-b"];

/// Puts a tree of `files` in every tenant and returns its hash.
async fn bundle(blobs: &Directory, files: &[(&str, &str)]) -> Hash {
    let mut leaves = Vec::new();
    for (path, text) in files {
        leaves.push(Leaf {
            path: ContentPath::parse(*path).unwrap(),
            hash: Hash::of(text),
            size: Bytes(text.len() as u64),
            modified: None,
        });
    }
    let tree = Tree::of(leaves).unwrap();
    for name in TENANTS {
        let tenant: Tenant = name.parse().unwrap();
        for (_, text) in files {
            blobs.put(&tenant, Hash::of(text), [text.as_bytes()]).await.unwrap();
        }
        blobs.put(&tenant, tree.hash(), [tree.bytes()]).await.unwrap();
    }
    tree.hash()
}

fn adapter(store: &Path, mode: Mode, wall: Duration) -> Adapter {
    let path = store.to_path_buf();
    let open: Open = Box::new(move || Directory::open(&path).unwrap());
    let settings = Settings {
        limits: Limits { wall, ..Limits::DEFAULT },
        gateway: "blobs.internal".parse::<Host>().unwrap(),
        forges: Vec::new(),
    };
    Container::new(
        Fake::new(open, mode, 7),
        Manual::new(jiff::Timestamp::UNIX_EPOCH, 8),
        Directory::open(store).unwrap(),
        settings,
    )
}

/// A store with a good bundle and a broken one in every tenant.
fn fresh() -> (Harness<Adapter, Directory>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let store = folder.path().join("blobs");
    let blobs = Directory::open(&store).unwrap();
    let page = ("index.md", "# Hello\n\nOne page, no code and no images.\n");
    let good = pollster::block_on(bundle(&blobs, &[page]));
    let broken = pollster::block_on(bundle(&blobs, &[page, ("ink.toml", "[site]\nno-such-key = 1\n")]));
    let harness = Harness {
        builder: adapter(&store, Mode::Honest, Duration::from_mins(10)),
        blobs,
        good: Source::Bundle(good),
        broken: Source::Bundle(broken),
    };
    (harness, folder)
}

build_conformance::suite!(fresh);

/// A request for the good bundle of `fresh`, and what it needs.
struct Rig {
    folder: tempfile::TempDir,
    request: Request,
}

impl Rig {
    fn new() -> Self {
        let (harness, folder) = fresh();
        let request = Request {
            build: BuildId::from_bytes([9; 16]),
            tenant: "site-a".parse().unwrap(),
            trigger: Trigger::Manual,
            source: harness.good.clone(),
            pin: None,
            base: ExternalUrl::parse("https://cstef.uses.ink").unwrap(),
        };
        Self { folder, request }
    }

    fn run(
        &self,
        mode: Mode,
        wall: Duration,
    ) -> (Result<Outcome, build::Error<<Adapter as Build>::Error>>, Vec<Event>) {
        let builder = adapter(&self.folder.path().join("blobs"), mode, wall);
        let mut events = Vec::new();
        let result = pollster::block_on(builder.run(&self.request, &mut events));
        (result, events)
    }
}

#[test]
fn a_builder_that_hangs_is_stopped_at_the_wall_time_and_the_log_still_ends() {
    let rig = Rig::new();
    let (result, events) = rig.run(Mode::Hangs, Duration::from_secs(5));
    assert!(matches!(result, Err(build::Error::Backend { source: Error::TimedOut { .. } })), "{result:?}");
    assert!(matches!(events.first(), Some(Event::Started { .. })), "{events:#?}");
    assert!(matches!(events.last(), Some(Event::Finished { status: build::Status::Failed, .. })), "{events:#?}");
}

#[test]
fn a_manifest_the_builder_never_stored_is_not_a_deploy() {
    let rig = Rig::new();
    let (result, _) = rig.run(Mode::Lies, Duration::from_mins(10));
    assert!(matches!(result, Err(build::Error::Backend { source: Error::Absent { .. } })), "{result:?}");
}

#[test]
fn a_blob_the_builder_dropped_after_building_is_not_a_deploy() {
    let rig = Rig::new();
    let (result, _) = rig.run(Mode::Drops, Duration::from_mins(10));
    assert!(matches!(result, Err(build::Error::Backend { source: Error::Absent { .. } })), "{result:?}");
}

#[test]
fn a_manifest_that_is_another_blob_is_refused() {
    let rig = Rig::new();
    let (result, _) = rig.run(Mode::Muddles, Duration::from_mins(10));
    assert!(matches!(result, Err(build::Error::Backend { source: Error::Manifest { .. } })), "{result:?}");
}

#[test]
fn a_source_on_the_hosts_disk_is_not_a_container_source() {
    let rig = Rig::new();
    let mut request = rig.request.clone();
    request.source = Source::Folder(rig.folder.path().to_path_buf());
    let builder = adapter(&rig.folder.path().join("blobs"), Mode::Honest, Duration::from_mins(10));
    let mut events = Vec::new();
    let result = pollster::block_on(builder.run(&request, &mut events));
    assert!(matches!(result, Err(build::Error::Unsupported { kind: build::Kind::Folder })), "{result:?}");
}
