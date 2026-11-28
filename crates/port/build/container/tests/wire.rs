//! The container adapter's pieces that need no builder: names, lines, the gateway and the wire.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests stop at the first surprise")]

extern crate uses_ink_build_container as container;

use blob::{Blob, Tenant};
use blob_dir::Directory;
use build::{BuildId, Request, Source, Trigger};
use container::wire::{Done, Frame, Job, Work};
use container::{Call, Gateway, GatewayLimits, Host, HostError, Lines, Refusal, Reply};
use model::{ExternalUrl, Hash};

#[test]
fn a_host_is_a_lower_case_dns_name() {
    for good in ["blobs.internal", "a", "git-hub.example.com", "x1.y2"] {
        assert_eq!(good.parse::<Host>().unwrap().as_str(), good);
    }
    for bad in ["", "Blobs", "-a", "a-", "a..b", ".a", "a.", "a_b", "a b"] {
        assert!(bad.parse::<Host>().is_err(), "{bad:?} parsed");
    }
    assert_eq!("x".repeat(254).parse::<Host>(), Err(HostError::Length { found: 254 }));
}

#[test]
fn lines_are_cut_whatever_the_chunks_are() {
    let text = b"{\"a\":1}\n\n{\"b\":2}\nrest";
    for size in 1..=text.len() {
        let mut lines = Lines::new(64);
        let mut got = Vec::new();
        for chunk in text.chunks(size) {
            got.extend(lines.push(chunk).unwrap());
        }
        assert_eq!(got, [b"{\"a\":1}".to_vec(), b"{\"b\":2}".to_vec()], "chunks of {size}");
        assert_eq!(lines.rest(), b"rest");
    }
    let mut lines = Lines::new(4);
    assert!(lines.push(b"12345").is_err(), "a line past the limit is refused");
}

#[test]
fn a_line_past_the_limit_is_refused_when_its_end_arrives_in_the_same_chunk() {
    let mut lines = Lines::new(4);
    assert!(lines.push(b"12345\n").is_err(), "a whole line past the limit is refused");
    let mut lines = Lines::new(4);
    assert_eq!(lines.push(b"1234\n").unwrap(), [b"1234".to_vec()], "a line at the limit is taken");
}

#[test]
fn a_frame_is_an_event_or_the_last_line() {
    assert!(
        matches!(Frame::read(br#"{"event":"rendered","files":1}"#).unwrap(), Frame::Event { tag, .. } if tag == "rendered")
    );
    assert_eq!(Frame::read(br#"{"done":"refused"}"#).unwrap(), Frame::Done(Done::Refused));
    for bad in [&b"not json"[..], br#"{"neither":1}"#, br#"{"done":"unknown"}"#, b"[1]"] {
        assert!(Frame::read(bad).is_err(), "{:?} read", String::from_utf8_lossy(bad));
    }
}

#[test]
fn a_job_names_no_tenant_and_a_host_folder_is_no_job() {
    let request = Request {
        build: BuildId::from_bytes([1; 16]),
        tenant: "site-a".parse().unwrap(),
        trigger: Trigger::Push,
        source: Source::Bundle(Hash::of("tree")),
        pin: None,
        base: ExternalUrl::parse("https://cstef.uses.ink").unwrap(),
    };
    let job = Job::of(&request).unwrap();
    assert_eq!(job.work, Work::Bundle { tree: Hash::of("tree") });
    let text = serde_json::to_string(&job).unwrap();
    assert!(!text.contains("site-a"), "the job names the tenant: {text}");
    let again = serde_json::from_str::<Job>(&text).unwrap().request().unwrap();
    assert_eq!(again.source, request.source);
    assert_eq!(again.tenant.as_str(), Job::TENANT);
    let folder = Request { source: Source::Folder("/tmp".into()), ..request };
    assert!(Job::of(&folder).is_err());
}

fn gateway() -> (Gateway<Directory>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let tenant: Tenant = "site-a".parse().unwrap();
    (Gateway::new(Directory::open(folder.path()).unwrap(), tenant, GatewayLimits { blob: 8 }), folder)
}

#[test]
fn the_gateway_stores_what_hashes_to_its_name_and_nothing_else() {
    pollster::block_on(async {
        let (gateway, _folder) = gateway();
        let hash = Hash::of("bytes");
        assert_eq!(
            gateway.handle(Call::Put { hash, body: b"bytes".to_vec() }).await.unwrap(),
            Reply::Stored { created: true }
        );
        assert_eq!(
            gateway.handle(Call::Put { hash, body: b"bytes".to_vec() }).await.unwrap(),
            Reply::Stored { created: false }
        );
        assert_eq!(gateway.handle(Call::Get(hash)).await.unwrap(), Reply::Found(b"bytes".to_vec()));
        assert!(matches!(gateway.handle(Call::Head(hash)).await.unwrap(), Reply::Size(size) if size.0 == 5));
        let wrong = gateway.handle(Call::Put { hash: Hash::of("other"), body: b"bytes".to_vec() }).await;
        assert!(matches!(wrong, Err(Refusal::Mismatch { .. })), "{wrong:?}");
        assert_eq!(wrong.unwrap_err().status(), 409);
        let big = gateway.handle(Call::Put { hash: Hash::of("123456789"), body: b"123456789".to_vec() }).await;
        assert!(matches!(big, Err(Refusal::TooLarge { size: 9, limit: 8 })), "{big:?}");
        assert_eq!(gateway.handle(Call::Get(Hash::of("absent"))).await.unwrap(), Reply::Missing);
    });
}

#[test]
fn the_gateway_serves_the_blob_routes_alone() {
    let hash = Hash::of("x");
    assert_eq!(Call::read("GET", &format!("/blobs/{hash}"), Vec::new()).unwrap(), Call::Get(hash));
    assert!(matches!(Call::read("PATCH", &format!("/blobs/{hash}"), Vec::new()), Err(Refusal::Method { .. })));
    for path in ["/", "/blobs/", "/blobs/not-a-hash", "/other/x", "/blobs/../x"] {
        assert!(matches!(Call::read("GET", path, Vec::new()), Err(Refusal::Path { .. })), "{path}");
    }
}

#[test]
fn the_tenant_of_a_gateway_is_the_only_one_its_store_is_asked_about() {
    pollster::block_on(async {
        let (gateway, folder) = gateway();
        let hash = Hash::of("ab");
        gateway.handle(Call::Put { hash, body: b"ab".to_vec() }).await.unwrap();
        let other: Tenant = "site-b".parse().unwrap();
        let store = Directory::open(folder.path()).unwrap();
        assert!(store.stat(&other, hash).await.unwrap().is_none());
        assert!(store.stat(gateway.tenant(), hash).await.unwrap().is_some());
    });
}
