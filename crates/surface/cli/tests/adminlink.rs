//! A lost first-run link is made again by `ink serve --admin-link` (decision 0301): it prints a
//! fresh single-use link for the owner and leaves, the lost link stops working, and a session that
//! already exists does not stop it.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "tests stop at the first surprise"
)]

use crate::rig;
use std::process::Command;

use rig::Server;

/// Runs `ink serve --data <server's> --admin-link` with `extra` flags.
fn relink(server: &Server, extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ink"))
        .args(["serve", "--data", server.data.to_str().unwrap()])
        .args(["--origin", &format!("http://localhost:{}", server.port)])
        .args(["--admin-link"])
        .args(extra)
        .output()
        .unwrap()
}

/// The path of the link a run printed on stdout.
fn path(out: &std::process::Output) -> String {
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let link = text.split_whitespace().find(|word| word.contains("/login/")).unwrap_or_else(|| panic!("{text}"));
    link[link.find("/login/").unwrap()..].to_owned()
}

#[test]
fn a_lost_first_run_link_is_made_again_and_a_session_does_not_stop_it() {
    let server = Server::start("admin-link", &[]);
    let lost = server.links().pop().unwrap();
    let lost = lost[lost.find("/login/").unwrap()..].to_owned();
    assert!(server.said().contains("--admin-link"), "the start says how to make another: {}", server.said());

    // the lost link is replaced: the new one signs in, the old one is gone
    let made = relink(&server, &[]);
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let fresh = path(&made);
    assert_ne!(fresh, lost);
    let old = server.browser().send(("POST", &lost), "");
    assert_ne!(old.status(), "303", "the lost link still works: {}", old.text);
    let mut owner = server.browser();
    let entered = owner.send(("POST", &fresh), "");
    assert_eq!(entered.status(), "303", "{}", entered.text);
    owner.keep(&entered);
    assert_eq!(owner.send(("GET", "/account"), "").status(), "200");
    let again = owner.send(("POST", &fresh), "");
    assert_ne!(again.status(), "303", "a link works once: {}", again.text);

    // a session exists now, and a link is still made, which works once as well
    let json = relink(&server, &["--json"]);
    assert!(json.status.success(), "{}", String::from_utf8_lossy(&json.stderr));
    let doc: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(doc["schema"], "uses.admin-link/v1", "{doc}");
    let second = doc["link"].as_str().unwrap();
    let second = second[second.find("/login/").unwrap()..].to_owned();
    let signed = server.browser().send(("POST", &second), "");
    assert_eq!(signed.status(), "303", "{}", signed.text);
    assert_eq!(owner.send(("GET", "/account"), "").status(), "200", "the first session is kept");
}

#[test]
fn the_flag_needs_a_data_folder_with_a_database_and_does_not_serve() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("admin-link-empty");
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(&root).unwrap();
    let bare = Command::new(env!("CARGO_BIN_EXE_ink")).args(["serve", "--admin-link"]).output().unwrap();
    assert!(!bare.status.success(), "no data folder is a usage error");
    let empty = Command::new(env!("CARGO_BIN_EXE_ink"))
        .args(["serve", "--data", root.to_str().unwrap(), "--admin-link"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&empty.stderr);
    assert!(!empty.status.success() && err.contains("serve.data.unusable") && err.contains("ink.db"), "{err}");
}
