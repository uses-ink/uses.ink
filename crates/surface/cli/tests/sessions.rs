//! A person names a session and sees it on the account page with when it was last used (decision
//! 0302): through the API, through the dashboard's form, and the typed refusals.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "tests stop at the first surprise"
)]

mod rig;

use rig::{Browser, Server};
use serde_json::json;

/// Signs `browser` in with the newest link the server printed.
fn enter(server: &Server, browser: &mut Browser<'_>) {
    let link = server.links().pop().unwrap();
    let path = link[link.find("/login/").unwrap()..].to_owned();
    let entered = browser.send(("POST", &path), "");
    assert_eq!(entered.status(), "303", "{}", entered.text);
    browser.keep(&entered);
}

/// Asks for a link for `address` and waits for the mail.
fn ask(server: &Server, address: &str) {
    let before = server.links().len();
    let asked = server.browser().send(("POST", "/v1/login"), &json!({ "address": address }).to_string());
    assert_eq!(asked.status(), "202", "{}", asked.text);
    let started = std::time::Instant::now();
    while server.links().len() == before {
        assert!(started.elapsed() < Server::PATIENCE, "no mail: {}", server.said());
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
fn a_session_is_named_listed_with_its_name_and_unnamed_and_only_by_its_person() {
    let server = Server::start("session-names", &["--signup", "open"]);
    let (mut here, mut there) = (server.browser(), server.browser());
    ask(&server, "ann@example.org");
    enter(&server, &mut here);
    ask(&server, "ann@example.org");
    enter(&server, &mut there);

    let listed = here.send(("GET", "/v1/sessions"), "").json();
    let other = listed.as_array().unwrap().iter().find(|row| row["current"] == false).unwrap().clone();
    assert!(other["label"].is_null(), "a session starts with no name: {other}");
    let id = other["id"].as_str().unwrap().to_owned();

    // the API names it, and the list says so with when it was last used
    let named = here.send(("PUT", &format!("/v1/sessions/{id}")), &json!({ "label": "work laptop" }).to_string());
    assert_eq!(named.status(), "200", "{}", named.text);
    let listed = here.send(("GET", "/v1/sessions"), "").json();
    let row = listed.as_array().unwrap().iter().find(|row| row["id"] == id.as_str()).unwrap().clone();
    assert_eq!((row["label"].as_str(), row["seen"].is_string()), (Some("work laptop"), true), "{row}");

    // the dashboard shows the name, escapes it, and offers a form to change it
    let named = here.send(("POST", &format!("/account/labels/{id}")), "label=phone+%3Cb%3E");
    assert_eq!(named.status(), "303", "{}", named.text);
    let page = here.send(("GET", "/account"), "");
    assert!(page.body().contains("<strong>phone &lt;b&gt;</strong>"), "{}", page.body());
    assert!(page.body().contains(&format!("action=\"/account/labels/{id}\"")), "{}", page.body());
    assert!(page.body().contains("last used"), "{}", page.body());

    // typed refusals: a name that is no name, a foreign origin, an id that is another person's
    let long = here.send(("PUT", &format!("/v1/sessions/{id}")), &json!({ "label": "x".repeat(65) }).to_string());
    assert_eq!((long.status(), long.problem().as_str()), ("400", "auth.session.label"), "{}", long.text);
    let blank = here.send(("PUT", &format!("/v1/sessions/{id}")), &json!({ "label": "" }).to_string());
    assert_eq!((blank.status(), blank.problem().as_str()), ("400", "auth.session.label"), "{}", blank.text);
    let foreign = here.send_with(
        ("POST", &format!("/account/labels/{id}")),
        &[("Origin", "http://evil.example")],
        "label=x",
    );
    assert_eq!(foreign.status(), "403", "{}", foreign.text);
    let mine = here.send(("GET", "/v1/sessions"), "").json();
    let here_id = mine.as_array().unwrap().iter().find(|row| row["current"] == true).unwrap()["id"].clone();
    ask(&server, "bob@example.org");
    let mut bob = server.browser();
    enter(&server, &mut bob);
    let stolen = bob.send(("PUT", &format!("/v1/sessions/{here_id}")), &json!({ "label": "mine now" }).to_string());
    assert_eq!((stolen.status(), stolen.problem().as_str()), ("404", "auth.session.missing"), "{}", stolen.text);

    // an empty name in the form takes it away, and ending the session ends its name with it
    let cleared = here.send(("POST", &format!("/account/labels/{id}")), "label=");
    assert_eq!(cleared.status(), "303", "{}", cleared.text);
    let listed = here.send(("GET", "/v1/sessions"), "").json();
    assert!(listed.as_array().unwrap().iter().find(|row| row["id"] == id.as_str()).unwrap()["label"].is_null());
    let ended = here.send(("POST", &format!("/account/sessions/{id}")), "");
    assert_eq!(ended.status(), "303", "{}", ended.text);
    let gone = here.send(("PUT", &format!("/v1/sessions/{id}")), &json!({ "label": "late" }).to_string());
    assert_eq!(gone.status(), "404", "{}", gone.text);
    assert_eq!(there.send(("GET", "/account"), "").status(), "401");
}
