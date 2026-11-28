//! A folder sent from the dashboard by a session, through the real binary and raw HTTP as a
//! browser makes it (decision 0330): the script's tree and blobs, the plain form's zip, and every
//! way the routes refuse. The session cookie and the origin check are the only credentials, and
//! the budgets are the ones `ink push` meets.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    reason = "tests stop at the first surprise"
)]

use crate::rig;

use std::time::{Duration, Instant};

use edge_api::archive::Writer;
use rig::{Browser, Got, Machine, Server};
use serde_json::{Value, json};

/// The path of the newest sign-in link the server printed.
fn link(server: &Server) -> String {
    let link = server.links().pop().unwrap();
    link[link.find("/login/").unwrap()..].to_owned()
}

/// The owner of the server, signed in by the first-run link as a page does.
fn owner(server: &Server) -> Browser<'_> {
    let mut browser = server.browser();
    let path = link(server);
    let entered = browser.send_bytes(("POST", &path), "");
    assert_eq!(entered.status(), "303", "{}", entered.text);
    browser.keep(&entered);
    browser
}

/// A machine holding the operator's key, with the site `diary` made for it.
fn diary(server: &Server) -> Machine<'_> {
    let mut machine = server.machine("laptop");
    machine.dir = server.root.join("site");
    std::fs::create_dir_all(&machine.dir).unwrap();
    let login = machine.ink(&["login", "--data", server.data.to_str().unwrap(), "--label", "e2e"]);
    assert_eq!(login.code, 0, "{}", login.said());
    let init = machine.ink(&["init", "--handle", "diary", "--json"]);
    assert_eq!(init.code, 0, "{}", init.said());
    machine
}

/// The `uses.tree/v1` document of files, sorted by path as a tree is.
fn tree(files: &[(&str, &str)]) -> String {
    let mut files = files.to_vec();
    files.sort_by_key(|(path, _)| *path);
    let leaves: Vec<Value> = files
        .iter()
        .map(|(path, text)| json!({ "path": path, "hash": blake3::hash(text.as_bytes()).to_hex().to_string(), "size": text.len() }))
        .collect();
    json!({ "schema": "uses.tree/v1", "files": leaves }).to_string()
}

/// A tar archive of blobs, each named by its hash.
fn blobs(texts: &[&str]) -> Vec<u8> {
    let mut writer = Writer::new(1 << 20);
    for text in texts {
        writer.file(&blake3::hash(text.as_bytes()).to_hex(), text.as_bytes()).unwrap();
    }
    writer.finish()
}

/// A zip of stored entries, as a person's file manager makes one.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let raw: Vec<(&str, u16, Vec<u8>, u32, u32)> =
        files.iter().map(|(name, data)| (*name, 0, data.to_vec(), crc(data), data.len() as u32)).collect();
    archive(&raw)
}

/// A zip with one entry deflated and a size that does not say how large it inflates.
fn bomb(zeros: usize) -> Vec<u8> {
    let packed = miniz_oxide::deflate::compress_to_vec(&vec![0_u8; zeros], 6);
    archive(&[("bomb.md", 8, packed, crc(&vec![0_u8; zeros]), 10)])
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 })
    })
}

/// The bytes of a zip from entries of name, method, compressed bytes, checksum and claimed size.
fn archive(files: &[(&str, u16, Vec<u8>, u32, u32)]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, method, packed, crc, size) in files {
        let at = out.len() as u32;
        let words = [*crc, packed.len() as u32, *size];
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0]);
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        for word in words {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(packed);
        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0; 4]);
        for word in words {
            central.extend_from_slice(&word.to_le_bytes());
        }
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 12]);
        central.extend_from_slice(&at.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// The body of a form with one file part called `archive`, as a browser writes it.
fn form(file: &[u8]) -> Vec<u8> {
    let head = "--xBoundary\r\nContent-Disposition: form-data; name=\"archive\"; filename=\"vault.zip\"\r\nContent-Type: application/zip\r\n\r\n";
    [head.as_bytes(), file, b"\r\n--xBoundary--\r\n"].concat()
}

/// Waits until the site of `handle` serves a page that holds `needle`.
fn serves(server: &Server, needle: &str) {
    let started = Instant::now();
    loop {
        let got = server.page("diary", "/");
        if got.body().contains(needle) {
            return;
        }
        assert!(
            started.elapsed() < Server::PATIENCE,
            "the site never served {needle:?}: {}{}",
            got.text,
            server.said()
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn problem(got: &Got) -> String {
    got.problem()
}

#[test]
fn a_session_sends_a_tree_then_the_blobs_it_lacks_and_the_site_builds() {
    let server = Server::start("upload-script", &["--site-ttl", "0"]);
    let owner = owner(&server);
    diary(&server);
    let files = [("index.md", "# From the browser\n"), ("about.md", "About it.\n")];

    let asked = owner.send_bytes(("POST", "/diary/upload/tree"), tree(&files));
    assert_eq!(asked.status(), "200", "{}", asked.text);
    assert_eq!(asked.json()["state"], "missing");
    assert_eq!(asked.json()["missing"].as_array().unwrap().len(), 2, "both blobs are new: {}", asked.text);

    let sent = owner.send_bytes(("POST", "/diary/upload/blobs"), blobs(&[files[0].1, files[1].1]));
    assert_eq!(sent.status(), "200", "{}", sent.text);
    assert_eq!(sent.json()["created"], 2);

    let queued = owner.send_bytes(("POST", "/diary/upload/tree"), tree(&files));
    assert_eq!(queued.status(), "201", "{}", queued.text);
    assert_eq!(queued.json()["state"], "queued");
    assert_eq!(queued.json()["files"], 2);
    serves(&server, "From the browser");

    let again = owner.send_bytes(("POST", "/diary/upload/tree"), tree(&files));
    assert!(matches!(again.status(), "200" | "201"), "a second send holds every blob: {}", again.text);
}

#[test]
fn the_plain_form_posts_a_zip_and_a_folder_around_everything_is_taken_off() {
    let server = Server::start("upload-zip", &["--site-ttl", "0"]);
    let owner = owner(&server);
    diary(&server);
    let archive =
        zip(&[("vault/index.md", b"# From a zip\n"), ("vault/.git/config", b"never"), ("vault/n/a.md", b"a\n")]);

    let sent = owner.send_bytes(("POST", "/diary/upload"), form(&archive));
    assert_eq!(sent.status(), "303", "{}", sent.text);
    assert_eq!(sent.header("location"), Some("/diary/deploys"));
    serves(&server, "From a zip");
}

#[test]
fn the_upload_page_is_a_form_with_a_module_script_and_no_inline_script() {
    let server = Server::start("upload-page", &["--site-ttl", "0"]);
    let owner = owner(&server);
    diary(&server);

    let page = owner.send_bytes(("GET", "/diary/upload"), "");
    assert_eq!(page.status(), "200", "{}", page.text);
    let body = page.body();
    assert_eq!(body.matches("<h1").count(), 1, "{body}");
    assert!(
        body.contains("enctype=\"multipart/form-data\"") && body.contains("name=\"archive\""),
        "the plain form: {body}"
    );
    assert!(body.contains("src=\"/upload.js\"") && !body.contains("<script>"), "one module, nothing inline: {body}");
    let policy = page.header("content-security-policy").unwrap();
    assert!(policy.contains("script-src 'self'"), "{policy}");

    let script = owner.send_bytes(("GET", "/upload.js"), "");
    assert_eq!(script.status(), "200", "{}", script.text);
    assert!(script.header("content-type").unwrap().contains("javascript"), "{}", script.text);
    assert!(script.body().contains("uses.tree/v1"), "the script speaks the tree");
    let hash = owner.send_bytes(("GET", "/blake3.js"), "");
    assert!(hash.body().contains("export function blake3"), "{}", hash.text);
    let site = owner.send_bytes(("GET", "/diary"), "");
    assert!(site.body().contains("/diary/upload"), "the Site screen links to it: {}", site.body());
}

#[test]
fn only_the_owner_with_a_session_from_the_page_may_send() {
    let server = Server::start("upload-auth", &["--site-ttl", "0", "--signup", "open"]);
    let owner = owner(&server);
    diary(&server);
    let files = [("index.md", "# x\n")];

    let nobody = server.browser().send_bytes(("POST", "/diary/upload/tree"), tree(&files));
    assert_eq!(nobody.status(), "401", "{}", nobody.text);
    assert_eq!(problem(&nobody), "unauthorized");

    let elsewhere =
        owner.send_with_bytes(("POST", "/diary/upload/tree"), &[("Origin", "http://evil.example")], tree(&files));
    assert_eq!(elsewhere.status(), "403", "{}", elsewhere.text);
    assert!(elsewhere.body().contains("auth.origin.refused"), "{}", elsewhere.text);
    let unsaid = owner.send_with_bytes(("POST", "/diary/upload/tree"), &[], tree(&files));
    assert_eq!(unsaid.status(), "403", "a post that says nothing of where it came from is refused: {}", unsaid.text);

    let before = server.links().len();
    let asked = server.browser().send_bytes(("POST", "/signin"), "address=ann%40example.org");
    assert_eq!(asked.status(), "303", "{}", asked.text);
    let started = Instant::now();
    while server.links().len() == before {
        assert!(started.elapsed() < Server::PATIENCE, "no mail: {}", server.said());
        std::thread::sleep(Duration::from_millis(100));
    }
    let ann = self::owner(&server);
    let foreign = ann.send_bytes(("POST", "/diary/upload/tree"), tree(&files));
    assert_eq!(foreign.status(), "403", "{}", foreign.text);
    assert_eq!(problem(&foreign), "account.site.foreign");
    let none = owner.send_bytes(("POST", "/nowhere/upload/tree"), tree(&files));
    assert_eq!(none.status(), "404", "{}", none.text);
}

#[test]
fn what_the_server_limits_is_refused_by_name_on_every_route() {
    let server = Server::start(
        "upload-budgets",
        &["--site-ttl", "0", "--upload-files", "2", "--upload-part", "4096", "--upload-tree", "600"],
    );
    let owner = owner(&server);
    diary(&server);

    let many = owner.send_bytes(("POST", "/diary/upload/tree"), tree(&[("a.md", "a"), ("b.md", "b"), ("c.md", "c")]));
    assert_eq!(many.status(), "413", "{}", many.text);
    assert_eq!(problem(&many), "source.files.over");
    let wide = owner.send_bytes(("POST", "/diary/upload/tree"), format!("{{\"pad\":\"{}\"}}", "x".repeat(700)));
    assert_eq!(wide.status(), "413", "a tree over its own budget is cut off: {}", wide.text);

    let wrong = owner.send_bytes(("POST", "/diary/upload/blobs"), {
        let mut writer = Writer::new(1 << 20);
        writer.file(&blake3::hash(b"one").to_hex(), b"two").unwrap();
        writer.finish()
    });
    assert_eq!(wrong.status(), "422", "{}", wrong.text);
    assert_eq!(problem(&wrong), "source.blob.mismatch");

    let bomb = owner.send_bytes(("POST", "/diary/upload"), form(&bomb(1_000_000)));
    assert_eq!(bomb.status(), "400", "{}", bomb.text);
    assert!(bomb.body().contains("source.zip.unreadable") && bomb.body().contains("inflate"), "{}", bomb.text);
    let two_files = zip(&[("a.md", b"a"), ("b.md", b"b"), ("c.md", b"c")]);
    let few = owner.send_bytes(("POST", "/diary/upload"), form(&two_files));
    assert!(few.body().contains("source.zip.unreadable"), "{}", few.text);
    let notzip = owner.send_bytes(("POST", "/diary/upload"), form(b"not a zip at all, not a zip at all"));
    assert!(notzip.body().contains("source.zip.unreadable"), "{}", notzip.text);
    let noform = owner.send_bytes(("POST", "/diary/upload"), "plain text");
    assert!(noform.body().contains("source.form.unreadable"), "{}", noform.text);
}
