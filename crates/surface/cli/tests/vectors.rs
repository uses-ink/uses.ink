//! The vectors the Obsidian plugin's TypeScript is held to (decision 0331): BLAKE3 of known
//! inputs, key ids of known seeds, and whole `Ink-Sig-1` headers of known requests, all made by
//! the Rust `sig` crate that the server verifies with. The file is committed; this test fails when
//! the crate and the file disagree, and `WRITE_VECTORS=1` writes the file again.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests stop at the first surprise")]

use std::path::PathBuf;

use serde_json::{Value, json};
use sig::{Audience, Base64, Created, Digest, Method, Nonce, Parts, Seed, Signer, Target};

/// The lengths that cross a block (64), a chunk (1024) and a subtree boundary of BLAKE3.
const LENGTHS: [usize; 15] = [0, 1, 63, 64, 65, 1023, 1024, 1025, 2048, 2049, 3072, 3073, 8192, 31744, 102_400];

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").unwrap();
        text
    })
}

fn input(length: usize) -> Vec<u8> {
    (0..length).map(|index| u8::try_from(index % 251).unwrap()).collect()
}

fn blake3_vectors() -> Vec<Value> {
    LENGTHS.iter().map(|&length| json!({ "length": length, "hash": hex(Digest::of(&input(length)).bytes()) })).collect()
}

fn request(fill: u8, (method, target): (&str, &str), body: &[u8], created: u64) -> Value {
    let seed = Seed::new([fill; 32]);
    let signer = Signer::from_seed(&seed);
    let audience = Audience::parse("api.uses.ink").unwrap();
    let (method_parsed, target_parsed) = (Method::parse(method).unwrap(), Target::parse(target).unwrap());
    let parts = Parts { audience: &audience, method: &method_parsed, target: &target_parsed, body };
    let nonce = [fill ^ 0x5a; 16];
    let header = signer.sign(&parts, Created::new(created), Nonce::new(nonce));
    json!({
        "key": seed.text().reveal(),
        "keyId": signer.id().to_string(),
        "audience": "api.uses.ink",
        "method": method,
        "target": target,
        "body": Base64::encode(body),
        "created": created,
        "nonce": Base64::encode(&nonce),
        "header": header.to_string(),
    })
}

fn vectors() -> Value {
    json!({
        "blake3": blake3_vectors(),
        "requests": [
            request(7, ("POST", "/v1/sites/0123456789abcdef0123456789abcdef/source"), b"{\"schema\":\"uses.tree/v1\",\"files\":[]}", 1_795_000_000),
            request(1, ("PUT", "/v1/sites/0123456789abcdef0123456789abcdef/source"), &input(2000), 1_795_000_123),
            request(200, ("GET", "/v1/sites?a=%C3%A9&a=1&b=2"), b"", 1_795_000_999),
        ],
    })
}

#[test]
fn the_plugin_vectors_are_what_the_sig_crate_makes() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../plugins/obsidian/test/vectors.json");
    let made = format!("{}\n", serde_json::to_string_pretty(&vectors()).unwrap());
    if std::env::var_os("WRITE_VECTORS").is_some() {
        std::fs::write(&path, &made).unwrap();
    }
    let committed = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}; run with WRITE_VECTORS=1", path.display()));
    assert_eq!(committed, made, "plugins/obsidian/test/vectors.json is stale; run with WRITE_VECTORS=1");
}
