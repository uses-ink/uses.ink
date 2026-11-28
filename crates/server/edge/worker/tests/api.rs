//! The API the Worker wires (`Hosting`, `Wired`), over the native adapters under it: SQLite rows
//! and a directory of blobs. What differs on a Worker is the adapters and the nonce store, and
//! `cargo xtask worker app` runs the whole product in workerd.

#![allow(clippy::unwrap_used, reason = "tests stop at the first surprise")]

extern crate uses_ink_edge_worker as edge_worker;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use blob_dir::Directory;
use clock::{Clock as _, Manual, System};
use db_sqlite::Sqlite;
use edge_api::{Answers, Method, Outbox, Payload, Remembered, Reply, Request};
use edge_worker::{Hosting, Migrations, Unready, Vars, Wired};
use jiff::Timestamp;
use queue_rows::Local as Queue;
use secret_local::Local as Sealer;
use serde_json::Value;
use sig::{Audience, Created, Nonce, Parts, Seed, Signer};

type Store = Arc<Sqlite>;
type Ports = Arc<(Store, Directory, Queue<Store>, Sealer)>;

/// Variables as a map.
struct Map(BTreeMap<&'static str, String>);

impl Vars for Map {
    fn var(&self, name: &str) -> Option<String> {
        self.0.get(name).cloned()
    }
}

const AUDIENCE: &str = "api.example.test";

fn signer() -> Signer {
    Signer::from_seed(&Seed::new([100; 32]))
}

fn variables() -> Map {
    let line = format!("ed25519-v1 {} operator", signer().public());
    Map(BTreeMap::from([
        ("ORIGIN", "https://example.test".to_owned()),
        ("API_HOST", AUDIENCE.to_owned()),
        ("OPERATOR_KEYS", line),
        ("AUTH_SKEW", "5".to_owned()),
        ("MAIL_URL", "https://mail.example.test/send".to_owned()),
        ("MAIL_FROM", "ink@example.test".to_owned()),
    ]))
}

/// What one test runs against: the API, its clock, and the folder the blobs are in.
struct Rig {
    api: Wired<Ports, Remembered, &'static Manual, System, authority_dns::Offline>,
    clock: &'static Manual,
    outbox: Outbox,
    _folder: tempfile::TempDir,
}

impl Rig {
    fn new(vars: &Map) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let db: Store = Arc::new(Sqlite::memory().unwrap());
        pollster::block_on(Migrations::steps().unwrap().apply(&db)).unwrap();
        let ports: Ports = Arc::new((
            db.clone(),
            Directory::open(folder.path().join("blobs")).unwrap(),
            Queue::new(db.clone()),
            Sealer::ephemeral().unwrap(),
        ));
        let clock: &'static Manual =
            Box::leak(Box::new(Manual::new(Timestamp::from_second(1_800_000_000).unwrap(), 0)));
        let hosting = Hosting::read(vars).unwrap();
        let outbox = hosting.entering().outbox().clone();
        let api =
            hosting.wire((ports, db), (Remembered::new(), Remembered::new()), (clock, System, authority_dns::Offline));
        Self { api, clock, outbox, _folder: folder }
    }

    fn request(method: Method, target: &str, authorization: Option<Vec<u8>>) -> Request {
        Request {
            method,
            path: target.to_owned(),
            query: None,
            authorization,
            headers: Vec::new(),
            cookie: None,
            origin: None,
            site: None,
            source: None,
            body: Payload::Whole(Vec::new()),
        }
    }

    /// The header `by` signs `method` of `target` with, now, and `nonce`.
    fn header(&self, method: &str, target: &str, nonce: u8) -> Vec<u8> {
        let method = sig::Method::parse(method).unwrap();
        let target = sig::Target::parse(target).unwrap();
        let audience = Audience::parse(AUDIENCE).unwrap();
        let parts = Parts { audience: &audience, method: &method, target: &target, body: b"" };
        let created = Created::new(u64::try_from(self.clock.now().as_second()).unwrap());
        signer().sign(&parts, created, Nonce::new([nonce; 16])).to_string().into_bytes()
    }

    fn answer(&self, request: &Request) -> (Reply, Value) {
        let reply = pollster::block_on(self.api.answer(request));
        let value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
        (reply, value)
    }
}

#[test]
fn a_missing_variable_is_named() {
    let mut vars = variables();
    vars.0.remove("ORIGIN");
    assert!(matches!(Hosting::read(&vars), Err(Unready::Missing { name: "ORIGIN" })));
}

#[test]
fn an_unusable_variable_is_named_with_its_cause() {
    let mut vars = variables();
    vars.0.insert("UPLOAD_BYTES", "lots".to_owned());
    let error = Hosting::read(&vars).unwrap_err();
    assert!(matches!(error, Unready::Invalid { name: "UPLOAD_BYTES", .. }), "{error}");
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn the_limits_are_the_variables_over_the_workers_own() {
    let mut vars = variables();
    vars.0.insert("UPLOAD_FILES", "7".to_owned());
    let limits = Hosting::read(&vars).unwrap().limits();
    assert_eq!(limits.files, 7);
    assert!(limits.archive < edge_api::Limits::default().archive);
}

#[test]
fn an_unsigned_call_is_told_how_to_sign() {
    let rig = Rig::new(&variables());
    let (reply, body) = rig.answer(&Rig::request(Method::Get, "/v1/sites", None));
    assert_eq!(reply.status.code(), 400);
    assert_eq!(body["problem"], "auth.signature.malformed");
}

#[test]
fn what_the_worker_lacks_is_answered_as_pending() {
    let rig = Rig::new(&variables());
    let id = "01".repeat(16);
    for (method, path) in [
        (Method::Get, "/".to_owned()),
        (Method::Get, "/login/abc".to_owned()),
        (Method::Get, "/approve/ABCD-EFGH".to_owned()),
        (Method::Get, "/v1/passkeys".to_owned()),
        (Method::Post, format!("/v1/sites/{id}/builds")),
    ] {
        let (reply, body) = rig.answer(&Rig::request(method, &path, None));
        assert_eq!(reply.status.code(), 501, "{path}");
        let code = if path.ends_with("/builds") { "worker.build.pending" } else { "worker.route.pending" };
        assert_eq!(body["problem"], code, "{path}");
        assert!(body["message"].as_str().unwrap().contains("planned"), "{path}");
    }
}

#[test]
fn a_signed_call_is_taken_once() {
    let rig = Rig::new(&variables());
    rig.clock.advance(Duration::from_secs(1));
    let header = rig.header("GET", "/v1/sites", 1);
    let (first, listed) = rig.answer(&Rig::request(Method::Get, "/v1/sites", Some(header.clone())));
    assert_eq!(first.status.code(), 200, "{listed}");
    let (again, refused) = rig.answer(&Rig::request(Method::Get, "/v1/sites", Some(header)));
    assert_ne!(again.status.code(), 200, "{refused}");
}

#[test]
fn a_link_asked_for_on_the_worker_signs_a_person_in_once() {
    let rig = Rig::new(&variables());
    let call = |method, path: &str, cookie: Option<&str>, body: &[u8]| {
        let mut request = Rig::request(method, path, None);
        request.origin = Some(format!("https://{AUDIENCE}"));
        request.cookie = cookie.map(|cookie| cookie.as_bytes().to_vec());
        request.source = Some("10.0.0.1".parse().unwrap());
        request.body = Payload::Whole(body.to_vec());
        let reply = pollster::block_on(rig.api.answer(&request));
        let body = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
        (reply, body)
    };
    let (asked, _) = call(Method::Post, "/v1/login", None, br#"{"address":"person@example.test"}"#);
    assert_eq!(asked.status.code(), 202);
    // the message waits in the outbox, which the courier of the Worker empties after the answer
    let message = rig.outbox.pop().unwrap();
    let text = message.template.to_string();
    let link = text.split_whitespace().find(|word| word.starts_with("https://api.example.test/login/")).unwrap();
    let token = link.rsplit('/').next().unwrap();
    let (entered, body) = call(Method::Post, &format!("/v1/login/{token}"), None, b"");
    assert_eq!(entered.status.code(), 200, "{body}");
    let cookie = entered.cookie.as_ref().unwrap().to_string();
    assert!(cookie.starts_with("__Host-ink-session="), "an https origin makes a host cookie: {cookie}");
    assert!(cookie.contains("Secure") && cookie.contains("HttpOnly"), "{cookie}");
    let held = cookie.split(';').next().unwrap();
    let (shown, _) = call(Method::Get, "/v1/session", Some(held), b"");
    assert_eq!(shown.status.code(), 200);
    let (again, _) = call(Method::Post, &format!("/v1/login/{token}"), None, b"");
    assert_eq!(again.status.code(), 404, "a link is spent once");
    let mut foreign = Rig::request(Method::Post, "/v1/login", None);
    foreign.origin = Some("https://elsewhere.test".to_owned());
    foreign.body = Payload::Whole(br#"{"address":"person@example.test"}"#.to_vec());
    let refused = pollster::block_on(rig.api.answer(&foreign));
    assert_eq!(refused.status.code(), 403);
}

#[test]
fn the_door_is_set_by_variables_and_a_plain_http_origin_must_be_local() {
    let mut vars = variables();
    vars.0.insert("SESSION_EXPIRY", "sometimes".to_owned());
    let error = Hosting::read(&vars).unwrap_err();
    assert!(matches!(error, Unready::Invalid { name: "SESSION_EXPIRY", .. }), "{error}");
    let mut vars = variables();
    vars.0.insert("ORIGIN", "http://uses.example".to_owned());
    let error = Hosting::read(&vars).unwrap_err();
    assert!(matches!(error, Unready::Invalid { name: "ORIGIN", .. }), "{error}");
    assert!(std::error::Error::source(&error).is_some());
    let mut vars = variables();
    vars.0.remove("MAIL_URL");
    assert!(matches!(Hosting::read(&vars).unwrap_err(), Unready::Missing { name: "MAIL_URL" }));
    let mut vars = variables();
    vars.0.insert("RATE_ADDRESS", "often".to_owned());
    assert!(matches!(Hosting::read(&vars).unwrap_err(), Unready::Invalid { name: "RATE_ADDRESS", .. }));
}
