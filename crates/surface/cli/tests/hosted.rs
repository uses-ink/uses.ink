//! The product Worker end to end, in workerd (decision 0201): the real `ink` signs the calls
//! that make a site, a built folder is put through intake, and the serve path of the same
//! Worker answers for it. A replayed request is refused, a suspended site answers 403, and what
//! the Worker does not have yet answers 501 with its code.
//!
//! It needs wrangler, workerd and a built Worker, so it is ignored until `cargo xtask worker app`
//! runs it with `HOSTED_APP` (the Worker's folder), `HOSTED_STATE` (where its local D1 is, with the
//! migrations applied) and `HOSTED_PORT`.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "tests stop at the first surprise"
)]

#[path = "../../../server/edge/api/tests/support/authenticator.rs"]
mod authenticator;
mod hostrig;
mod keyed;

use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use authenticator::Authenticator;
use hostrig::{Browser, Dev, Got, Laptop, Mailbox, Ran, Told, Wire, Zone, tarred};
use serde_json::{Value, json};
use sig::{Seed, Signer};

#[test]
#[ignore = "needs wrangler and workerd: run it with `cargo xtask worker app`"]
fn the_product_worker_makes_a_site_serves_it_refuses_a_replay_and_suspends_it() {
    let told = Told::read();
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-hosted");
    std::fs::remove_dir_all(&root).ok();
    let (data, home, site) = (root.join("data"), root.join("home"), root.join("site"));
    for dir in [&data, &home, &site] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let port = told.port;
    let (audience, api) = (format!("api.localhost:{port}"), format!("http://api.localhost:{port}"));
    let once = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_ink"))
            .arg("-C")
            .arg(&site)
            .args(args)
            .env_clear()
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("INK_API", &api)
            .env("INK_TIMEOUT", "30")
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .output()
            .unwrap();
        Ran {
            code: out.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    };
    // a nonce object that was just built refuses a key for one window, as the boot rule says
    let ink = |args: &[&str]| {
        let mut ran = once(args);
        for _ in 0..40 {
            if !ran.err.contains("auth.server.restarting") && !ran.out.contains("auth.server.restarting") {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
            ran = once(args);
        }
        ran
    };

    // the operator's keys: the key `ink` keeps, and one this test signs with by hand
    let login = ink(&["login", "--data", data.to_str().unwrap(), "--label", "e2e"]);
    assert_eq!(login.code, 0, "{}{}", login.out, login.err);
    let hand = keyed::Keyed::operator(&data, &audience);
    let operators = std::fs::read_to_string(data.join("operator-keys")).unwrap();
    let mailbox = Mailbox::start(told.port + 2000);
    let zone = Zone::start(told.port + 3000);
    let dev = Dev::start(&told, operators.trim(), (&root.join("worker.log"), &mailbox, &zone));
    let wire = Wire { port };
    let sign = |method: &str, target: &str, body: &[u8]| hand.sign(method, target, body);
    // the same wait for the hand-signed key, with a fresh signature each time
    let signed = |route: (&str, &str), body: &[u8]| {
        let mut got = wire.send(&audience, route, (&[("Authorization", &sign(route.0, route.1, body))], body));
        for _ in 0..40 {
            if got.status != 503 || !got.text().contains("auth.server.restarting") {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
            got = wire.send(&audience, route, (&[("Authorization", &sign(route.0, route.1, body))], body));
        }
        got
    };
    let mut said = Vec::new();

    // nothing is taken unsigned, and what the Worker lacks says so
    let unsigned = wire.send(&audience, ("GET", "/v1/sites"), (&[], b""));
    assert_eq!(unsigned.status, 400, "{}\n{}", unsigned.text(), dev.said());
    assert_eq!(unsigned.json()["problem"], "auth.signature.malformed");
    let pending = wire.send(&audience, ("GET", "/"), (&[], b""));
    assert_eq!(
        (pending.status, pending.json()["problem"].clone()),
        (501, json!("worker.route.pending")),
        "{}",
        pending.text()
    );
    said.push(format!("e2e not-yet route answered 501 in {} ms", pending.millis));

    // a key asks to be enrolled: it waits for a person, who cannot sign in on the Worker yet
    let device = Signer::from_seed(&Seed::new([42; 32]));
    let ask = json!({ "key": device.public().to_string(), "label": "phone", "purpose": "device" }).to_string();
    let asked = wire.send(&audience, ("POST", "/v1/enrol"), (&[], ask.as_bytes()));
    assert_eq!(asked.status, 201, "{}\n{}", asked.text(), dev.said());
    assert!(asked.json()["user_code"].as_str().is_some_and(|code| code.len() == 9), "{}", asked.text());
    said.push(format!("e2e enrol answered 201 in {} ms", asked.millis));

    // the real ink makes the site, signing as the operator
    let init = ink(&["init", "--handle", "diary", "--json"]);
    assert_eq!(init.code, 0, "{}{}\n{}", init.out, init.err, dev.said());
    let linked: Value = serde_json::from_str(init.out.lines().last().unwrap()).unwrap();
    let id = linked["site"].as_str().unwrap().to_owned();

    // the real ink builds the folder, and the archive of it is the intake
    std::fs::write(site.join("index.md"), "# Hosted on a Worker\n").unwrap();
    std::fs::write(site.join("about.md"), "# About\n\nA second page.\n").unwrap();
    let out = site.join("out");
    let built = ink(&["build", "-o", out.to_str().unwrap()]);
    assert_eq!(built.code, 0, "{}{}", built.out, built.err);
    let archive = tarred(&out);
    let path = format!("/v1/sites/{id}/deploy");
    let put = signed(("PUT", &path), &archive);
    assert_eq!(put.status, 201, "{}\n{}", put.text(), dev.said());
    assert_eq!(put.json()["published"], "live", "{}", put.text());
    said.push(format!("e2e intake of {} bytes answered 201 in {} ms", archive.len(), put.millis));

    // the serve path of the same Worker answers for it
    let host = format!("diary.localhost:{port}");
    let page = wire.send(&host, ("GET", "/"), (&[], b""));
    assert_eq!(page.status, 200, "{}\n{}", page.text(), dev.said());
    assert!(page.text().contains("Hosted on a Worker"), "{}", page.text());
    let again = wire.send(&host, ("GET", "/"), (&[], b""));
    said.push(format!("e2e page served in {} ms, then {} ms", page.millis, again.millis));
    let about = wire.send(&host, ("GET", "/about"), (&[], b""));
    assert_eq!(about.status, 200, "{}", about.text());
    let ranged = wire.send(&host, ("GET", "/"), (&[("Range", "bytes=0-3")], b""));
    assert_eq!(ranged.status, 206, "{}", ranged.text());
    assert_eq!(ranged.body.len(), 4);
    assert!(ranged.header("content-range").is_some_and(|value| value.starts_with("bytes 0-3/")), "{}", ranged.head);
    assert_eq!(wire.send(&host, ("GET", "/nothing-here"), (&[], b"")).status, 404);
    assert_eq!(wire.send(&format!("nobody.localhost:{port}"), ("GET", "/"), (&[], b"")).status, 404);

    // the listing is signed, and the same signature twice is taken once
    let listed = sign("GET", "/v1/sites", b"");
    let first = wire.send(&audience, ("GET", "/v1/sites"), (&[("Authorization", &listed)], b""));
    assert_eq!(first.status, 200, "{}\n{}", first.text(), dev.said());
    assert!(first.text().contains("diary"), "{}", first.text());
    let replay = wire.send(&audience, ("GET", "/v1/sites"), (&[("Authorization", &listed)], b""));
    assert_ne!(replay.status, 200, "a replayed signature was taken: {}", replay.text());
    assert!(replay.status == 401 || replay.status == 409, "{} {}", replay.status, replay.text());
    said.push(format!(
        "e2e signed call {} ms, replay refused with {} in {} ms",
        first.millis, replay.status, replay.millis
    ));

    // a suspended site answers 403 with none of its bytes, and serves again once it is reinstated
    let suspend = format!("/v1/sites/{id}/suspend");
    let body = br#"{"kind":"spam"}"#;
    let done = signed(("POST", &suspend), body);
    assert_eq!(done.status, 200, "{}", done.text());
    let held = wire.send(&host, ("GET", "/"), (&[], b""));
    assert_eq!(held.status, 403, "{}", held.text());
    assert!(!held.text().contains("Hosted on a Worker"), "a suspended site served its bytes");
    let reinstate = format!("/v1/sites/{id}/reinstate");
    let back = signed(("POST", &reinstate), b"");
    assert_eq!(back.status, 200, "{}", back.text());
    assert_eq!(wire.send(&host, ("GET", "/"), (&[], b"")).status, 200);

    // a person signs in by the mailed link, over the same D1 as everything else
    let mut browser = Browser::new(&wire, &audience);
    assert_eq!(browser.send(("GET", "/v1/session"), "").status, 401, "no session before the link");
    let person = r#"{"address":"person@example.test"}"#;
    let asked_at = std::time::Instant::now();
    let asked = browser.send(("POST", "/v1/login"), person);
    assert_eq!(asked.status, 202, "{}\n{}", asked.text(), dev.said());
    assert_eq!(asked.json(), json!({ "requested": true }));
    let mail = mailbox.until(1);
    said.push(format!(
        "e2e link asked in {} ms, the relay had the message {} ms after the ask",
        asked.millis,
        asked_at.elapsed().as_millis()
    ));
    assert_eq!(mail[0]["to"], "person@example.test");
    assert_eq!(mail[0]["from"], "ink@localhost");
    assert!(mail[0]["subject"].as_str().is_some_and(|subject| !subject.is_empty()), "{}", mail[0]);
    assert!(mail[0]["text"].as_str().unwrap().contains("15 minutes"), "{}", mail[0]);
    let token = Mailbox::token(&mail[0]);
    let spend = format!("/v1/login/{token}");
    // looking at a link does not spend it, and signs nobody in
    let looked = browser.send(("GET", &spend), "");
    assert_eq!((looked.status, looked.json()["purpose"].clone()), (200, json!("login")), "{}", looked.text());
    assert!(Browser::sets(&looked).is_empty(), "a GET signed somebody in");
    let entered = browser.send(("POST", &spend), "");
    assert_eq!(entered.status, 200, "{}\n{}", entered.text(), dev.said());
    assert_eq!(entered.json()["created_account"], json!(true), "{}", entered.text());
    let cookie = Browser::sets(&entered).remove(0);
    assert!(cookie.starts_with("ink-session="), "{cookie}");
    for attribute in ["HttpOnly", "SameSite=Lax", "Path=/"] {
        assert!(cookie.contains(attribute), "{attribute} in {cookie}");
    }
    assert!(!cookie.contains("Secure"), "a local http origin cannot hold a Secure cookie: {cookie}");
    assert!(!entered.text().contains(cookie.split(';').next().unwrap().split_once('=').unwrap().1), "secret in body");
    said.push(format!("e2e link redeemed in {} ms", entered.millis));
    let shown = browser.send(("GET", "/v1/session"), "");
    assert_eq!(shown.status, 200, "{}", shown.text());
    assert!(shown.json()["expires"].as_str() < shown.json()["limit"].as_str(), "a sliding session: {}", shown.text());
    assert_eq!(browser.send(("POST", &spend), "").status, 404, "a link is spent once");
    assert_eq!(browser.send(("GET", &spend), "").status, 404);
    // the origin check: a state change comes from the dashboard's origin or from nowhere
    let nowhere = browser.send_with(("POST", "/v1/login"), &[], person);
    assert_eq!((nowhere.status, nowhere.json()["problem"].clone()), (403, json!("auth.origin.refused")));
    let foreign = browser.send_with(("POST", "/v1/login"), &[("Origin", "http://elsewhere.localhost")], person);
    assert_eq!(foreign.status, 403, "{}", foreign.text());
    assert_eq!(mailbox.taken().len(), 1, "a refused ask sent mail");
    // a second sign-in, and the first session is revoked by the second
    let mut other = Browser::new(&wire, &audience);
    assert_eq!(other.send(("POST", "/v1/login"), person).status, 202);
    let second = Mailbox::token(&mailbox.until(2)[1]);
    let second = other.send(("POST", &format!("/v1/login/{second}")), "");
    assert_eq!(second.status, 200, "{}", second.text());
    assert_eq!(second.json()["created_account"], json!(false), "the address has its account now");
    let listed = other.send(("GET", "/v1/sessions"), "");
    let rows = listed.json();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{}", listed.text());
    assert_eq!(rows.iter().filter(|row| row["current"] == json!(true)).count(), 1);
    let first = rows.iter().find(|row| row["current"] == json!(false)).unwrap()["id"].as_str().unwrap().to_owned();
    assert!(!listed.text().contains("ink-session"), "a secret in the list");
    let revoked = other.erase(&format!("/v1/sessions/{first}"));
    assert_eq!(revoked.status, 200, "{}", revoked.text());
    assert_eq!(browser.send(("GET", "/v1/session"), "").status, 401, "a revoked session still works");
    assert_eq!(other.send(("GET", "/v1/session"), "").status, 200);
    // limits: the address may ask four times an hour, and the fifth is told when to come back
    for _ in 0..2 {
        assert_eq!(other.send(("POST", "/v1/login"), person).status, 202);
    }
    let limited = other.send(("POST", "/v1/login"), person);
    assert_eq!(limited.status, 429, "{}", limited.text());
    assert!(limited.header("retry-after").is_some_and(|seconds| seconds.parse::<u64>().is_ok()), "{}", limited.head);
    assert_eq!(limited.json()["problem"], "auth.rate.limited");
    // ending a session clears its cookie
    let ended = other.erase("/v1/session");
    assert_eq!(ended.status, 200, "{}", ended.text());
    assert!(Browser::sets(&ended).iter().any(|line| line.contains("Max-Age=0")), "{}", ended.head);
    assert_eq!(other.send(("GET", "/v1/session"), "").status, 401);
    assert_eq!(mailbox.until(4).len(), 4, "every accepted ask sent one message");
    said.push("e2e sign-in: 4 messages, sessions listed, revoked and ended, the fifth ask refused with 429".to_owned());

    // a person approves a machine's key: the operator's key and a device key are two accounts
    let sign_in = |address: &str| {
        let seen = mailbox.taken().len();
        let mut person = Browser::new(&wire, &audience);
        let body = json!({ "address": address }).to_string();
        assert_eq!(person.send(("POST", "/v1/login"), &body).status, 202);
        let token = Mailbox::token(&mailbox.until(seen + 1)[seen]);
        assert_eq!(person.send(("POST", &format!("/v1/login/{token}")), "").status, 200);
        person
    };
    let mut owner = sign_in("owner@example.test");
    let laptop = Laptop::new(&root, "laptop", &api);
    let nobody = laptop.ink(&["whoami"]);
    assert_eq!(nobody.code, 3, "no key yet: {}", nobody.said());
    let enrolling = std::time::Instant::now();
    let (code, text) = laptop.approved(&mut owner, &["login", "--label", "laptop", "--poll", "1", "--wait", "60"]);
    assert_eq!(code, 0, "{text}\n{}", dev.said());
    assert!(text.contains("enrolled"), "{text}");
    assert!(!text.contains("ink-ed25519-1:"), "the private key was printed: {text}");
    said.push(format!(
        "e2e a device key was asked, compared, approved and enrolled in {} ms",
        enrolling.elapsed().as_millis()
    ));
    let who = laptop.ink(&["whoami", "--json"]);
    assert_eq!((who.code, who.json()["label"].clone()), (0, json!("laptop")), "{}", who.said());
    let keys = laptop.ink(&["key", "list", "--json"]);
    assert_eq!(keys.code, 0, "{}", keys.said());
    assert_eq!(keys.json()["keys"].as_array().unwrap().len(), 1, "{}", keys.out);
    // the person's account is not the operator's: the sites of one are not the sites of the other
    let init = laptop.ink(&["init", "--handle", "garden", "--json"]);
    assert_eq!(init.code, 0, "{}\n{}", init.said(), dev.said());
    let theirs = init.json()["site"].as_str().unwrap().to_owned();
    let listed = signed(("GET", "/v1/sites"), b"");
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert!(listed.text().contains("diary") && !listed.text().contains("garden"), "{}", listed.text());
    let own = laptop.ink(&["key", "list", "--json"]).json();
    assert_eq!(own["keys"].as_array().unwrap().len(), 1, "the person's account holds its own key alone: {own}");
    // the operator's key is no approver: it signs requests, it has no session
    let ask = json!({ "key": Signer::from_seed(&Seed::new([43; 32])).public().to_string(), "label": "tablet", "purpose": "device" });
    let asked = wire.send(&audience, ("POST", "/v1/enrol"), (&[], ask.to_string().as_bytes()));
    assert_eq!(asked.status, 201, "{}", asked.text());
    let waiting = format!("/v1/approve/{}", asked.json()["user_code"].as_str().unwrap());
    let by_key = signed(("GET", &waiting), b"");
    assert_eq!(by_key.status, 401, "{}", by_key.text());
    let nobody = Browser::new(&wire, &audience).send(("GET", &waiting), "");
    assert_eq!(nobody.status, 401, "{}", nobody.text());
    // a deploy key for the one site, made by the laptop and approved by the person
    let keyfile = root.join("ci.key");
    let key = keyfile.to_str().unwrap();
    let (code, text) = laptop.approved(
        &mut owner,
        &["key", "add", "--site", &theirs, "--label", "ci", "--out", key, "--poll", "1", "--wait", "30"],
    );
    assert_eq!(code, 0, "{text}");
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&keyfile).unwrap().permissions());
    assert_eq!(mode & 0o077, 0, "the private key is readable by its owner alone");
    let mut ci = Laptop::new(&root, "ci", &api);
    ci.env.push(("INK_KEY_FILE".to_owned(), key.to_owned()));
    assert_eq!(ci.ink(&["whoami"]).code, 0, "a deploy key signs");
    let refused = ci.ink(&["key", "add", "--label", "more", "--poll", "1", "--wait", "5"]);
    assert_ne!(refused.code, 0, "a deploy key may deploy and may not make a key: {}", refused.said());
    // revoking the key ends it at once
    let listed = laptop.ink(&["key", "list", "--json"]).json();
    let deploy = listed["keys"].as_array().unwrap().iter().find(|row| row["label"] == "ci").unwrap().clone();
    let revoked = laptop.ink(&["key", "revoke", deploy["fingerprint"].as_str().unwrap()]);
    assert_eq!(revoked.code, 0, "{}", revoked.said());
    assert_eq!(ci.ink(&["whoami"]).code, 3, "a revoked key is a sign-in error");
    // guessing codes closes the gate for a while, for everyone
    let held =
        ["AAAA-AAAA", "BBBB-BBBB", "CCCC-CCCC"].map(|code| owner.send(("GET", &format!("/v1/approve/{code}")), ""));
    assert!(held.iter().all(|got| got.status == 404), "{:?}", held.iter().map(Got::text).collect::<Vec<_>>());
    let closed = owner.send(("GET", "/v1/approve/DDDD-DDDD"), "");
    assert_eq!(
        (closed.status, closed.json()["problem"].clone()),
        (429, json!("auth.enrolment.limited")),
        "{}",
        closed.text()
    );
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(owner.send(("GET", &waiting), "").status, 200, "the gate opens again");
    // the person pushes a folder: a source folder is refused by name, a built one is published
    laptop.write("index.md", "# Garden\n\nA source folder.\n");
    let source = laptop.ink(&["push", "--wait", "60"]);
    assert_ne!(source.code, 0, "a source folder cannot be built on the Worker: {}", source.said());
    assert!(source.said().contains("worker.build.pending"), "{}\n{}", source.said(), dev.said());
    let output = laptop.dir.join("built");
    let rendered = laptop.ink(&["build", "-o", output.to_str().unwrap()]);
    assert_eq!(rendered.code, 0, "{}", rendered.said());
    let folder = laptop.within("built");
    let linked = folder.ink(&["init", "--site", &theirs, "--json"]);
    assert_eq!(linked.code, 0, "{}", linked.said());
    let pushing = std::time::Instant::now();
    let pushed = folder.ink(&["push", "--wait", "60"]);
    assert_eq!(pushed.code, 0, "{}\n{}", pushed.said(), dev.said());
    said.push(format!("e2e ink push of a built folder finished in {} ms", pushing.elapsed().as_millis()));
    let garden = format!("garden.localhost:{port}");
    let served = wire.send(&garden, ("GET", "/"), (&[], b""));
    assert_eq!(served.status, 200, "{}\n{}", served.text(), dev.said());
    assert!(served.text().contains("A source folder"), "{}", served.text());
    said.push(format!("e2e the pushed site was served in {} ms", served.millis));
    let again = folder.ink(&["push", "--wait", "60"]);
    assert_eq!(again.code, 0, "pushing the same tree twice is quiet: {}", again.said());

    // a passkey is registered by a person signed in by mail, and signs them in again
    let (origin, rp) = (format!("http://{audience}"), "api.localhost");
    let phone = Authenticator::synced(1, &origin, rp);
    let elsewhere = Authenticator::synced(2, "https://evil.example", rp);
    let asked = owner.send(("POST", "/v1/passkeys/options"), &json!({ "label": "x" }).to_string());
    let forged = elsewhere.create(&asked.json());
    let refused = owner.send(("POST", "/v1/passkeys"), &json!({ "label": "x", "credential": forged }).to_string());
    assert!(refused.status >= 400 && refused.status < 500, "an origin claimed in the client data: {}", refused.text());
    let options = owner.send(("POST", "/v1/passkeys/options"), &json!({ "label": "phone" }).to_string());
    assert_eq!(options.status, 200, "{}\n{}", options.text(), dev.said());
    assert_eq!(options.json()["rp"]["id"], rp);
    let handle = sig::Base64::decode_vec(options.json()["user"]["id"].as_str().unwrap()).unwrap();
    let registering = std::time::Instant::now();
    let credential = phone.create(&options.json());
    let added =
        owner.send(("POST", "/v1/passkeys"), &json!({ "label": "phone", "credential": credential }).to_string());
    assert_eq!(added.status, 201, "registration passes in workerd: {}\n{}", added.text(), dev.said());
    said.push(format!("e2e a passkey was registered in {} ms", registering.elapsed().as_millis()));
    let listed = owner.send(("GET", "/v1/passkeys"), "").json();
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert!(listed[0].get("key").is_none(), "no key material in the list: {listed}");
    let mut fresh = Browser::new(&wire, &audience);
    let signing = std::time::Instant::now();
    let challenge = fresh.send(("POST", "/v1/passkeys/challenge"), "");
    assert_eq!(challenge.status, 200, "{}\n{}", challenge.text(), dev.said());
    let credential = phone.get(&challenge.json(), &handle);
    let signed = fresh.send(("POST", "/v1/passkeys/session"), &json!({ "credential": credential }).to_string());
    assert_eq!(signed.status, 200, "sign-in passes in workerd: {}\n{}", signed.text(), dev.said());
    assert_eq!(fresh.send(("GET", "/v1/session"), "").status, 200, "the passkey's session is a cookie");
    said.push(format!("e2e a passkey signed in in {} ms", signing.elapsed().as_millis()));
    let mut again = Browser::new(&wire, &audience);
    let challenge = again.send(("POST", "/v1/passkeys/challenge"), "");
    let mut tampered = phone.get(&challenge.json(), &handle);
    tampered["signature"] = json!("AAAA");
    let bad = again.send(("POST", "/v1/passkeys/session"), &json!({ "credential": tampered }).to_string());
    assert!(bad.status >= 400 && bad.status < 500, "a tampered signature signs nobody in: {}", bad.text());
    assert_eq!(again.send(("GET", "/v1/session"), "").status, 401);

    // a custom domain is claimed, proved by a TXT record read over DNS-over-HTTPS, and then serves
    let added = folder.ink(&["domain", "add", "www.example.org", "--json"]);
    assert_eq!(added.code, 0, "{}\n{}", added.said(), dev.said());
    let record = added.json()["record"].clone();
    assert_eq!(record["host"], "_uses-ink.www.example.org");
    let proof = record["value"].as_str().unwrap().to_owned();
    let foreign = format!("www.example.org:{port}");
    assert_eq!(wire.send(&foreign, ("GET", "/"), (&[], b"")).status, 404, "a claim serves nothing");
    let early = folder.ink(&["domain", "prove", "www.example.org"]);
    assert_ne!(early.code, 0, "{}", early.said());
    assert!(early.said().contains("publish the TXT record"), "{}", early.said());
    zone.publish("uses-ink-domain=00000000000000000000000000000000");
    assert_ne!(folder.ink(&["domain", "prove", "www.example.org"]).code, 0, "another token proves nothing");
    zone.publish(&proof);
    let proving = std::time::Instant::now();
    let proved = folder.ink(&["domain", "prove", "www.example.org", "--json"]);
    assert_eq!(proved.code, 0, "{}\n{}", proved.said(), dev.said());
    assert_eq!(proved.json()["state"], "proven");
    said.push(format!("e2e a domain was proved over DNS-over-HTTPS in {} ms", proving.elapsed().as_millis()));
    let asked = zone.asked();
    assert!(
        asked.iter().all(|line| line.contains("name=_uses-ink.www.example.org") && line.ends_with("json=true")),
        "{asked:?}"
    );
    let custom = wire.send(&foreign, ("GET", "/"), (&[], b""));
    assert_eq!(custom.status, 200, "the proved name serves the site: {}\n{}", custom.text(), dev.said());
    assert!(custom.text().contains("A source folder"), "{}", custom.text());
    assert_eq!(folder.ink(&["domain", "remove", "www.example.org"]).code, 0);
    assert_eq!(wire.send(&foreign, ("GET", "/"), (&[], b"")).status, 404, "a removed name serves nothing");
    said.push("e2e a proved custom domain served the site and a removed one did not".to_owned());

    // logout: the key revokes itself and the machine forgets it
    let out = laptop.ink(&["logout", "--json"]);
    assert_eq!(out.code, 0, "{}", out.said());
    assert_eq!(laptop.ink(&["whoami"]).code, 3);
    said.push(
        "e2e approval: keys listed and revoked, the operator and a device are two accounts, the gate closed on guesses"
            .to_owned(),
    );

    for line in &said {
        writeln!(std::io::stdout(), "{line}").unwrap();
    }
    // `cargo xtask worker app` reads the numbers from here and puts them in its report
    if let Ok(path) = std::env::var("HOSTED_REPORT") {
        std::fs::write(path, said.join("\n")).unwrap();
    }
}
