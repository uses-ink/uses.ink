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

mod hostrig;
mod keyed;

use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use hostrig::{Browser, Dev, Mailbox, Ran, Told, Wire, tarred};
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
    let dev = Dev::start(&told, operators.trim(), (&root.join("worker.log"), &mailbox));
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
    let session = wire.send(&audience, ("POST", "/v1/passkeys/start"), (&[], b"{}"));
    assert_eq!(session.status, 501, "{}", session.text());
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
    let link = format!("/v1/login/{token}");
    // looking at a link does not spend it, and signs nobody in
    let looked = browser.send(("GET", &link), "");
    assert_eq!((looked.status, looked.json()["purpose"].clone()), (200, json!("login")), "{}", looked.text());
    assert!(Browser::sets(&looked).is_empty(), "a GET signed somebody in");
    let entered = browser.send(("POST", &link), "");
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
    assert_eq!(browser.send(("POST", &link), "").status, 404, "a link is spent once");
    assert_eq!(browser.send(("GET", &link), "").status, 404);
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
    let revoked = other.send(("DELETE", &format!("/v1/sessions/{first}")), "");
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
    let ended = other.send(("DELETE", "/v1/session"), "");
    assert_eq!(ended.status, 200, "{}", ended.text());
    assert!(Browser::sets(&ended).iter().any(|line| line.contains("Max-Age=0")), "{}", ended.head);
    assert_eq!(other.send(("GET", "/v1/session"), "").status, 401);
    assert_eq!(mailbox.until(4).len(), 4, "every accepted ask sent one message");
    said.push("e2e sign-in: 4 messages, sessions listed, revoked and ended, the fifth ask refused with 429".to_owned());

    for line in &said {
        writeln!(std::io::stdout(), "{line}").unwrap();
    }
    // `cargo xtask worker app` reads the numbers from here and puts them in its report
    if let Ok(path) = std::env::var("HOSTED_REPORT") {
        std::fs::write(path, said.join("\n")).unwrap();
    }
}
