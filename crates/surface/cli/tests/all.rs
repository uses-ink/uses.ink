//! Every integration test of `ink` in one binary. Each test file was its own binary, and each
//! binary was a link of the whole dependency tree (a link is most of what a test costs to build,
//! see docs/build-speed.md); one binary links once. Tests stay isolated the way they were: nextest
//! runs every test in a process of its own, and the files are modules, so the test names read
//! `<file>::<test>` (`.config/nextest.toml` selects by that prefix).
//!
//! A test file is listed here, and `every_test_file_is_listed` fails when one is not, because
//! cargo no longer finds files by itself (`autotests = false` in `Cargo.toml`).

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests stop at the first surprise")]

// helpers the files share
#[path = "../../../server/edge/api/tests/support/authenticator.rs"]
mod authenticator;
#[path = "../../../core/https/tests/support/forge.rs"]
mod forge;
mod guard;
mod hostrig;
mod keyed;
mod rig;

// the test files
mod abuse;
mod adminlink;
mod blocks;
mod bundle;
mod colour;
mod dashboard;
mod domains;
mod failure;
mod git;
mod help;
mod hosted;
mod hosted_builds;
mod incremental;
mod json;
mod keys;
mod livelog;
mod measure;
mod orgs;
mod out;
mod passkey;
mod preview;
mod previews;
mod push;
mod quiet;
mod repos;
mod select;
mod selfhost;
mod serve;
mod sessions;
mod signin;
#[path = "site/main.rs"]
mod site;
mod tree;
mod upload;
mod vault;
mod vectors;

/// A file in `tests/` that no `mod` above names would never run.
#[test]
fn every_test_file_is_listed() {
    let source = include_str!("all.rs");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        if path.extension().is_some_and(|ext| ext == "rs") && stem != "all" {
            assert!(source.contains(&format!("mod {stem};")), "tests/{stem}.rs is not listed in tests/all.rs");
        }
    }
}
