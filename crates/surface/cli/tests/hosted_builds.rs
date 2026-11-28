//! The build object of the product Worker in workerd (decisions 0280 and 0281), and a Worker that
//! cannot start (decision 0371): the live log route
//! is wired to the API and the object binding, so a build that does not exist answers a typed 404
//! and an unsigned call is refused as malformed, where a route the Worker lacks answers 501.
//!
//! It needs wrangler, workerd and a built Worker, so it is ignored until `cargo xtask worker app`
//! runs it with `HOSTED_APP`, `HOSTED_STATE` and `HOSTED_PORT`.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "tests stop at the first surprise"
)]

use crate::keyed;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// What the test is told by `cargo xtask worker app`.
struct Told {
    app: PathBuf,
    state: PathBuf,
    port: u16,
}

impl Told {
    fn read() -> Self {
        let var = |name: &str| {
            std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set: run `cargo xtask worker app`"))
        };
        Self {
            app: var("HOSTED_APP").into(),
            state: var("HOSTED_STATE").into(),
            port: var("HOSTED_PORT").parse().unwrap(),
        }
    }
}

/// `wrangler dev --local` with the Worker, stopped with its whole process group when dropped.
struct Dev {
    child: Child,
    log: PathBuf,
}

impl Dev {
    /// Starts the Worker with `operators` as the operator's keys, and waits until it listens.
    fn start(told: &Told, operators: &str, log: &Path) -> Self {
        Self::boot(told, operators, log, None)
    }

    /// The same, without the variable that starts with `without`: a binding the Worker lacks.
    fn boot(told: &Told, operators: &str, log: &Path, without: Option<&str>) -> Self {
        let port = told.port;
        let file = std::fs::File::create(log).unwrap();
        let vars = [
            format!("ORIGIN:http://localhost:{port}"),
            format!("API_HOST:api.localhost:{port}"),
            format!("OPERATOR_KEYS:{operators}"),
            "AUTH_SKEW:5".to_owned(),
            "LOOKUP_TTL:0".to_owned(),
            // the Worker will not start without a relay; this test never signs anyone in
            "MAIL_URL:http://127.0.0.1:9/send".to_owned(),
            "MAIL_FROM:ink@localhost".to_owned(),
            // a key for this run only: nothing sealed under it is worth keeping
            "SEALING_KEY:6a09e667f3bcc908b2fb1366ea957d3e3adec17512775099da2f59b4e9e8b3a5".to_owned(),
        ];
        let mut command = Command::new("wrangler");
        command
            .current_dir(&told.app)
            .args(["dev", "--local", "--enable-containers=false", "--ip", "127.0.0.1", "--port"])
            .arg(port.to_string())
            .arg("--inspector-port")
            .arg((u32::from(port) + 1000).to_string())
            .arg("--persist-to")
            .arg(&told.state)
            .env("CI", "1")
            .env("WRANGLER_SEND_METRICS", "false")
            .stdin(Stdio::null())
            .stdout(file.try_clone().unwrap())
            .stderr(file)
            .process_group(0);
        for var in vars.iter().filter(|var| !without.is_some_and(|name| var.starts_with(name))) {
            command.arg("--var").arg(var);
        }
        let child = command.spawn().unwrap();
        let dev = Self { child, log: log.to_path_buf() };
        let started = Instant::now();
        while !dev.said().contains("Ready on") {
            assert!(started.elapsed() < Duration::from_secs(180), "wrangler did not start:\n{}", dev.said());
            std::thread::sleep(Duration::from_millis(200));
        }
        dev
    }

    fn said(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        let group = format!("-{}", self.child.id());
        drop(Command::new("kill").args(["-TERM", "--", &group]).status());
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(Command::new("kill").args(["-KILL", "--", &group]).status());
        drop(self.child.wait());
    }
}

/// What a raw HTTP call got back.
struct Got {
    status: u16,
    head: String,
    body: Vec<u8>,
    millis: u128,
}

impl Got {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("{error}: {}", String::from_utf8_lossy(&self.body)))
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(found, _)| found.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    }
}

/// A raw HTTP/1.1 client: the Worker is reached by address and named by `Host`.
struct Wire {
    port: u16,
}

impl Wire {
    /// One call, answered in full.
    fn send(&self, host: &str, (method, target): (&str, &str), (extra, body): (&[(&str, &str)], &[u8])) -> Got {
        let started = Instant::now();
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let mut head = format!(
            "{method} {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (name, value) in extra {
            write!(head, "{name}: {value}\r\n").unwrap();
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        let split =
            bytes.windows(4).position(|window| window == b"\r\n\r\n").unwrap_or_else(|| panic!("no head in {bytes:?}"));
        let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        let mut body = bytes[split + 4..].to_vec();
        if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            body = Self::unchunk(&body);
        }
        Got { status, head, body, millis: started.elapsed().as_millis() }
    }

    /// The body of a chunked answer.
    fn unchunk(mut rest: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let line_end = rest.windows(2).position(|window| window == b"\r\n").unwrap();
            let size = usize::from_str_radix(
                std::str::from_utf8(&rest[..line_end]).unwrap().split(';').next().unwrap().trim(),
                16,
            )
            .unwrap();
            rest = &rest[line_end + 2..];
            if size == 0 {
                return out;
            }
            out.extend_from_slice(&rest[..size]);
            rest = &rest[size + 2..];
        }
    }
}

#[test]
#[ignore = "needs wrangler and workerd: run it with `cargo xtask worker app`"]
fn the_live_log_route_reaches_the_api_and_a_build_that_does_not_exist_is_a_typed_404() {
    let told = Told::read();
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-hosted-builds");
    std::fs::remove_dir_all(&root).ok();
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let port = told.port;
    let audience = format!("api.localhost:{port}");
    let hand = keyed::Keyed::operator(&data, &audience);
    let operators = std::fs::read_to_string(data.join("operator-keys")).unwrap();
    let dev = Dev::start(&told, operators.trim(), &root.join("worker.log"));
    let wire = Wire { port };
    let build = "0123456789abcdef0123456789abcdef";
    let target = format!("/v1/builds/{build}/log");

    let unsigned = wire.send(&audience, ("GET", &target), (&[], b""));
    assert_eq!(unsigned.status, 400, "{}\n{}", unsigned.text(), dev.said());
    assert_eq!(unsigned.json()["problem"], "auth.signature.malformed");

    // the nonce object just built refuses a key for one window: ask again with a fresh signature
    let mut got = wire.send(&audience, ("GET", &target), (&[("Authorization", &hand.sign("GET", &target, b""))], b""));
    for _ in 0..40 {
        if got.status != 503 || !got.text().contains("auth.server.restarting") {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
        got = wire.send(&audience, ("GET", &target), (&[("Authorization", &hand.sign("GET", &target, b""))], b""));
    }
    assert_eq!(got.status, 404, "{}\n{}", got.text(), dev.said());
    assert_ne!(got.json()["problem"], "worker.route.pending", "the live log is a route, not a plan");
}

#[test]
#[ignore = "needs wrangler and workerd: run it with `cargo xtask worker app`"]
fn a_worker_that_cannot_start_answers_a_typed_code_and_names_nothing_while_its_log_does() {
    let told = Told::read();
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-hosted-start");
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(&root).unwrap();
    let port = told.port;
    let audience = format!("api.localhost:{port}");
    // the sealing key is a binding of the Worker: without it the isolate cannot start
    let dev = Dev::boot(&told, "", &root.join("worker.log"), Some("SEALING_KEY:"));
    let wire = Wire { port };

    let got = wire.send(&audience, ("GET", "/v1/sites"), (&[], b""));
    assert_eq!(got.status, 503, "{}\n{}", got.text(), dev.said());
    let problem = got.json();
    assert_eq!(problem["problem"], "worker.sealing.unusable");
    assert_eq!(problem["fields"]["fix"], "the operator log has the cause");
    assert_eq!(problem["causes"], serde_json::json!([]));
    let body = got.text();
    assert!(!body.contains("SEALING_KEY"), "the answer names the binding: {body}");
    assert!(!body.to_ascii_lowercase().contains("binding"), "the answer names a binding: {body}");

    let said = dev.said();
    assert!(said.contains("worker.unserved") && said.contains("SEALING_KEY"), "the log lacks the cause:\n{said}");
    // the same failure again is answered the same and said no more
    let before = said.matches("worker.unserved").count();
    let again = wire.send(&audience, ("GET", "/v1/sites"), (&[], b""));
    assert_eq!(again.status, 503);
    assert_eq!(dev.said().matches("worker.unserved").count(), before, "a repeated failure was said again");
}
