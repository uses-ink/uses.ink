//! Every integration test of the host-native crate in one binary. Each test file was its own binary, and each
//! binary was a link of the whole dependency tree (a link is most of what a test costs to build,
//! see docs/build-speed.md); one binary links once. Tests stay isolated the way they were: nextest
//! runs every test in a process of its own, and the files are modules, so the test names read
//! `<file>::<test>` (`.config/nextest.toml` selects by that prefix).
//!
//! A test file is listed here, and `every_test_file_is_listed` fails when one is not, because
//! cargo no longer finds files by itself (`autotests = false` in `Cargo.toml`).

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests stop at the first surprise")]

extern crate uses_ink_host_native as host_native;

// helpers the files share
#[path = "support/origin.rs"]
mod origin;
#[path = "../../../../core/https/tests/support/server.rs"]
mod server;

// the test files
mod cache;
mod fetch;
mod folder;
mod git;
mod highlight;
mod https;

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
