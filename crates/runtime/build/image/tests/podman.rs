//! The builder image against the container adapter, in a real container (decision 0282).
//!
//! The image is built with podman and run read-only with every capability dropped. The blob
//! gateway is this test: a loopback HTTP server over [`build_container::Gateway`] on a folder store, which is
//! what the Worker's egress handler is hosted. The adapter starts the container, posts a job,
//! relays the events, and checks what the builder stored. It needs podman, so it is ignored until
//! run on a host that has it (`farm --host farm-a cargo test -p uses-ink-build-image --test podman -- --ignored`).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::expect_used,
    clippy::unused_async_trait_impl,
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    reason = "tests stop at the first surprise, and blocking calls stand where the port is async"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::Duration;

use blob::{Blob, Tenant};
use blob_dir::Directory;
use build::{Build, BuildId, Event, Leaf, Outcome, Request, Source, Tree, Trigger};
use build_container::{Body, Call, Container, Containers, Gateway, GatewayLimits, Host, Limits, Settings, Spec};
use clock::System;
use model::{Bytes, ContentPath, ExternalUrl, Hash};

const IMAGE: &str = "uses-ink-builder-test";
const TENANT: &str = "site-a";

/// What the test's podman and sockets fail with.
#[derive(Debug)]
enum Trouble {
    Podman(String),
    Io(std::io::Error),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Podman(said) => write!(out, "podman: {said}"),
            Self::Io(_) => out.write_str("a socket failed"),
        }
    }
}

impl std::error::Error for Trouble {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            Self::Podman(_) => None,
        }
    }
}

/// The answer, read from the container's socket as it comes, unchunked: the builder streams, and a
/// Worker's `fetch` hands the body over without the framing.
struct Stream(BufReader<TcpStream>);

impl Body for Stream {
    type Error = Trouble;

    async fn chunk(&mut self) -> Result<Option<Vec<u8>>, Trouble> {
        let mut size = String::new();
        self.0.read_line(&mut size).map_err(Trouble::Io)?;
        let length =
            usize::from_str_radix(size.trim(), 16).map_err(|_| Trouble::Podman(format!("chunk size {size:?}")))?;
        if length == 0 {
            return Ok(None);
        }
        let mut buffer = vec![0_u8; length + 2];
        self.0.read_exact(&mut buffer).map_err(Trouble::Io)?;
        buffer.truncate(length);
        Ok(Some(buffer))
    }
}

/// The builder image as a container of podman.
struct Podman {
    name: String,
    port: u16,
    gateway: u16,
}

impl Podman {
    fn run(args: &[&str]) -> Result<String, Trouble> {
        let out = Command::new("podman").args(args).output().map_err(Trouble::Io)?;
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        if out.status.success() { Ok(text) } else { Err(Trouble::Podman(format!("{args:?}: {text}"))) }
    }

    /// Reads an HTTP answer's head, leaving the body on the reader.
    fn head(reader: &mut BufReader<TcpStream>) -> Result<u16, Trouble> {
        let mut line = String::new();
        reader.read_line(&mut line).map_err(Trouble::Io)?;
        let status = line.split_whitespace().nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
        loop {
            line.clear();
            reader.read_line(&mut line).map_err(Trouble::Io)?;
            if line == "\r\n" || line.is_empty() {
                return Ok(status);
            }
        }
    }
}

impl Containers for Podman {
    type Error = Trouble;
    type Body = Stream;

    async fn start(&self, spec: &Spec) -> Result<(), Trouble> {
        assert_eq!(spec.tenant.as_str(), TENANT);
        let gateway = format!("GATEWAY=http://127.0.0.1:{}", self.gateway);
        let port = format!("BUILDER_PORT={}", self.port);
        Self::run(&[
            "run",
            "-d",
            "--rm",
            "--name",
            &self.name,
            "--read-only",
            "--tmpfs",
            "/tmp",
            "--cap-drop",
            "all",
            "--security-opt",
            "no-new-privileges",
            "--network",
            "host",
            "-e",
            &gateway,
            "-e",
            &port,
            IMAGE,
        ])?;
        for _ in 0..100 {
            if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", self.port)) {
                stream
                    .write_all(b"GET /health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
                    .map_err(Trouble::Io)?;
                if Self::head(&mut BufReader::new(stream))? == 200 {
                    return Ok(());
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(Trouble::Podman(format!("the container never answered /health: {}", Self::run(&["logs", &self.name])?)))
    }

    async fn post(&self, job: Vec<u8>) -> Result<Stream, Trouble> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(Trouble::Io)?;
        let head =
            format!("POST /build HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", job.len());
        stream.write_all(head.as_bytes()).map_err(Trouble::Io)?;
        stream.write_all(&job).map_err(Trouble::Io)?;
        let mut reader = BufReader::new(stream);
        let status = Self::head(&mut reader)?;
        assert_eq!(status, 200, "the builder refused the job");
        Ok(Stream(reader))
    }

    async fn stop(&self) -> Result<(), Trouble> {
        Self::run(&["rm", "-f", &self.name]).map(drop)
    }
}

/// The gateway on loopback, served until the process ends: one request a connection.
fn serve(gateway: Gateway<Directory>, listener: TcpListener) {
    for stream in listener.incoming() {
        let mut stream = stream.unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut parts = line.split_whitespace();
        let (method, path) = (parts.next().unwrap().to_owned(), parts.next().unwrap().to_owned());
        let mut length = 0_usize;
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0_u8; length];
        reader.read_exact(&mut body).unwrap();
        let answer = match Call::read(&method, &path, body) {
            Ok(call) => pollster::block_on(gateway.handle(call)),
            Err(refusal) => Err(refusal),
        };
        let (status, payload, size) = match answer {
            Ok(build_container::Reply::Stored { created }) => (if created { 201 } else { 200 }, Vec::new(), None),
            Ok(build_container::Reply::Found(bytes)) => (200, bytes, None),
            Ok(build_container::Reply::Size(size)) => (200, Vec::new(), Some(size.0)),
            Ok(_) => (404, Vec::new(), None),
            Err(refusal) => (refusal.status(), refusal.to_string().into_bytes(), None),
        };
        let length = size.unwrap_or(payload.len() as u64);
        let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        if method != "HEAD" {
            stream.write_all(&payload).unwrap();
        }
    }
}

fn free() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// A bundle of `files` in the tenant's blobs.
async fn bundle(blobs: &Directory, files: &[(&str, &str)]) -> Hash {
    let tenant: Tenant = TENANT.parse().unwrap();
    let mut leaves = Vec::new();
    for (path, text) in files {
        blobs.put(&tenant, Hash::of(text), [text.as_bytes()]).await.unwrap();
        leaves.push(Leaf {
            path: ContentPath::parse(*path).unwrap(),
            hash: Hash::of(text),
            size: Bytes(text.len() as u64),
            modified: None,
        });
    }
    let tree = Tree::of(leaves).unwrap();
    blobs.put(&tenant, tree.hash(), [tree.bytes()]).await.unwrap();
    tree.hash()
}

#[test]
#[ignore = "needs podman: run it with `farm --host farm-a cargo test -p uses-ink-build-image --test podman -- --ignored`"]
fn the_image_builds_a_site_through_the_gateway_and_refuses_a_broken_one() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let built = Command::new("podman")
        .args(["build", "--format", "docker", "-f", "crates/port/build/container/image/Dockerfile", "-t", IMAGE, "."])
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(built.success(), "the image did not build");
    let folder = tempfile::tempdir().unwrap();
    let blobs = Directory::open(folder.path()).unwrap();
    let page = ("index.md", "# Hello\n\nA page built in a container.\n");
    let good = pollster::block_on(bundle(&blobs, &[page, ("about.md", "# About\n\nAnother.\n")]));
    let broken = pollster::block_on(bundle(&blobs, &[page, ("ink.toml", "[site]\nno-such-key = 1\n")]));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway_port = listener.local_addr().unwrap().port();
    let gateway =
        Gateway::new(Directory::open(folder.path()).unwrap(), TENANT.parse().unwrap(), GatewayLimits::DEFAULT);
    std::thread::spawn(move || serve(gateway, listener));
    let podman = Podman { name: format!("builder-test-{}", std::process::id()), port: free(), gateway: gateway_port };
    let settings =
        Settings { limits: Limits::DEFAULT, gateway: "blobs.internal".parse::<Host>().unwrap(), forges: Vec::new() };
    let adapter = Container::new(podman, System, Directory::open(folder.path()).unwrap(), settings);
    let request = |source| Request {
        build: BuildId::from_bytes([5; 16]),
        tenant: TENANT.parse().unwrap(),
        trigger: Trigger::Manual,
        source,
        pin: None,
        base: ExternalUrl::parse("https://cstef.uses.ink").unwrap(),
    };
    let tenant: Tenant = TENANT.parse().unwrap();
    let before = pollster::block_on(blobs.list(&tenant)).unwrap().len();

    let mut events: Vec<Event> = Vec::new();
    let outcome = pollster::block_on(adapter.run(&request(Source::Bundle(broken)), &mut events)).unwrap();
    assert!(matches!(outcome, Outcome::Refused), "{outcome:?} {events:#?}");
    assert_eq!(pollster::block_on(blobs.list(&tenant)).unwrap().len(), before, "a refused build stored blobs");

    let mut events: Vec<Event> = Vec::new();
    let outcome = pollster::block_on(adapter.run(&request(Source::Bundle(good)), &mut events)).unwrap();
    let Outcome::Built(built) = outcome else { panic!("not built: {events:#?}") };
    assert!(built.manifest.entries().len() >= 2, "{:?}", built.manifest);
    assert!(matches!(events.first(), Some(Event::Started { .. })));
    assert!(matches!(events.last(), Some(Event::Finished { status: build::Status::Succeeded, .. })));
    assert!(
        events.iter().any(|event| matches!(event, Event::Relayed(relayed) if relayed.was.as_str() == "rendered")),
        "{events:#?}"
    );
    assert!(pollster::block_on(blobs.list(&tenant)).unwrap().len() > before);
}
