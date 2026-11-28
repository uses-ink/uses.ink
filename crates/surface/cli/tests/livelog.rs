//! A build that runs is read before it ends (decision 0300): the dashboard's build page shows what
//! it has said so far and checks again, `ink logs` prints the events and follows the build to its
//! end, and `ink status` has the same events once they are stored. The server is the real binary
//! and the build is a site big enough to take a while.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "tests stop at the first surprise"
)]

use crate::rig;
use std::process::Command;
use std::time::{Duration, Instant};

use rig::{Machine, Server};

/// Pages in the site: a build of them takes about a second on a debug binary, so it is seen
/// running, and it still lets the whole test end well inside the 20 s ceiling of a CI run.
const PAGES: usize = 300;

/// The most the whole test may take. Past this it fails by name instead of being killed by the
/// runner, and its message says where the time went.
const BUDGET: Duration = Duration::from_secs(15);

/// A site of many pages, so its build runs long enough to be seen running.
fn big(machine: &Machine<'_>) {
    for page in 0..PAGES {
        let text =
            format!("---\ntitle: Page {page}\n---\n# Page {page}\n\nBody of page {page}, with some words in it.\n");
        machine.write(&format!("posts/p{page}.md"), &text);
    }
    machine.write("index.md", "# Slow\n");
}

#[test]
fn a_running_build_shows_what_it_has_said_on_its_page_and_in_the_terminal() {
    let began = Instant::now();
    // the server refuses signed calls for as long as its skew window after it starts (10 s by the
    // rig's default), and nothing here needs the window: the machine and the server share a clock
    let server = Server::start("live-log", &["--site-ttl", "0", "--auth-skew", "1"]);
    let link = server.links().pop().unwrap();
    let path = link[link.find("/login/").unwrap()..].to_owned();
    let mut owner = server.browser();
    let entered = owner.send(("POST", &path), "");
    assert_eq!(entered.status(), "303", "{}", entered.text);
    owner.keep(&entered);

    let mut machine = server.machine("owner");
    machine.dir = server.root.join("site");
    std::fs::create_dir_all(&machine.dir).unwrap();
    let logged = machine.ink(&["login", "--data", server.data.to_str().unwrap(), "--label", "owner"]);
    assert_eq!(logged.code, 0, "{}", logged.said());
    let init = machine.ink(&["init", "--handle", "slow", "--json"]);
    assert_eq!(init.code, 0, "{}", init.said());
    big(&machine);
    let pushed = machine.ink(&["push", "--no-wait", "--json"]);
    assert_eq!(pushed.code, 0, "{}", pushed.said());
    let build = pushed.json()["build"].as_str().unwrap().to_owned();

    // the page of the build, while it runs: what it said so far, and the note that it asks again
    let route = format!("/slow/deploys/{build}");
    let started = Instant::now();
    loop {
        let page = owner.send(("GET", &route), "");
        assert_eq!(page.status(), "200", "{}", page.text);
        let running = page.body().contains("has not ended");
        if running && page.body().contains("started") {
            assert!(page.body().contains("http-equiv=\"refresh\""), "a page that runs asks again: {}", page.body());
            break;
        }
        assert!(running || started.elapsed() < Duration::from_secs(1), "the build ended before it was seen");
        assert!(started.elapsed() < Server::PATIENCE, "no event of the running build was shown: {}", page.body());
        std::thread::sleep(Duration::from_millis(2));
    }

    // the terminal follows the build to its end and prints each event once, in order
    let logs = machine.ink(&["logs", &build[..8], "--poll", "20", "--json"]);
    assert_eq!(logs.code, 0, "{}", logs.said());
    let events = logs.json()["events"].as_array().unwrap().clone();
    let names: Vec<&str> = events.iter().map(|event| event["event"].as_str().unwrap()).collect();
    assert_eq!(names.first(), Some(&"started"), "{names:?}");
    assert!(names.contains(&"finished") && names.contains(&"published"), "{names:?}");
    assert_eq!(logs.json()["open"], false, "{}", logs.out);

    // after the end the page and the command both read the stored log, which is the same events
    let again = machine.ink(&["logs", "--no-wait"]);
    assert_eq!(again.code, 0, "{}", again.said());
    assert!(again.out.contains("started") && again.out.contains("published"), "{}", again.said());
    let ended = owner.send(("GET", &route), "");
    assert!(!ended.body().contains("has not ended") && !ended.body().contains("http-equiv=\"refresh\""));
    let status = machine.ink(&["status", "--json"]);
    assert!(status.json().get("doing").is_none(), "nothing runs now: {}", status.out);
    let took = began.elapsed();
    assert!(
        took < BUDGET,
        "the test took {took:?} of {BUDGET:?}; the pages and the server's boot dominate it, and {PAGES} is the knob"
    );
}

#[test]
fn a_count_of_zero_for_what_the_server_keeps_of_running_builds_is_refused_by_name() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("live-zero");
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(root.join("served")).unwrap();
    for flag in ["--live-builds", "--live-events"] {
        let ran = Command::new(env!("CARGO_BIN_EXE_ink"))
            .args(["serve", root.join("served").to_str().unwrap(), "--data", root.join("data").to_str().unwrap()])
            .args(["--addr", "127.0.0.1:0", flag, "0"])
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&ran.stderr);
        assert!(!ran.status.success() && err.contains(flag), "{flag}: {err}");
    }
}
