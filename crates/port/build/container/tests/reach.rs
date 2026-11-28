//! The builder's reach of a forge (decision 0372): its own repository's two smart HTTP requests
//! carry the credential, and everything else is refused before the forge sees it.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "tests stop at the first surprise"
)]

extern crate uses_ink_build_container as container;

use std::cell::RefCell;
use std::convert::Infallible;

use container::{Answered, Ask, Credential, Forge, Forwarded, Forwarding, Refused, Repo, RepoError, Upstream};

const TOKEN: &str = "forge-token-of-the-operator";

/// A forge that records what it was sent, in full, and answers `status`.
struct Recorder {
    sent: RefCell<Vec<Forwarded>>,
    status: u16,
}

impl Recorder {
    fn new(status: u16) -> Self {
        Self { sent: RefCell::new(Vec::new()), status }
    }
}

impl Upstream for &Recorder {
    type Reply = &'static str;
    type Error = Infallible;

    fn send(
        &self,
        forwarded: Forwarded,
    ) -> impl std::future::Future<Output = Result<Answered<&'static str>, Infallible>> {
        self.sent.borrow_mut().push(forwarded);
        std::future::ready(Ok(Answered { status: self.status, reply: "the forge's answer" }))
    }
}

fn repo() -> Repo {
    "https://forge.example/acme/site".parse().unwrap()
}

fn forge(recorder: &Recorder) -> Forge<&Recorder> {
    Forge::new(repo(), Some(Credential::new(TOKEN)), recorder)
}

/// One request of the builder: method, host, path and query, on the default port and without a
/// user name.
fn ask<'a>(method: &'a str, host: &'a str, (path, query): (&'a str, Option<&'a str>)) -> Ask<'a> {
    Ask { method, host, port: None, userinfo: false, path, query, headers: &[] }
}

const REFS: Option<&str> = Some("service=git-upload-pack");

#[test]
fn the_two_requests_of_a_fetch_of_its_repository_pass_with_the_credential() {
    let recorder = Recorder::new(200);
    let forge = forge(&recorder);
    let headers = [
        ("Git-Protocol".to_owned(), "version=2".to_owned()),
        ("Authorization".to_owned(), "Bearer the-builder-made-this-up".to_owned()),
        ("Cookie".to_owned(), "a=b".to_owned()),
        ("Content-Type".to_owned(), "application/x-git-upload-pack-request".to_owned()),
    ];
    let mut refs = ask("GET", "forge.example", ("/acme/site.git/info/refs", REFS));
    refs.headers = &headers;
    let mut pack = ask("POST", "forge.example", ("/acme/site/git-upload-pack", None));
    pack.headers = &headers;
    assert_eq!(pollster::block_on(forge.forward(&refs, Vec::new())).unwrap(), "the forge's answer");
    pollster::block_on(forge.forward(&pack, b"0032want abc\n".to_vec())).unwrap();

    let sent = recorder.sent.borrow();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].method, "GET");
    assert_eq!(sent[0].url, "https://forge.example/acme/site.git/info/refs?service=git-upload-pack");
    assert_eq!(sent[1].method, "POST");
    assert_eq!(sent[1].url, "https://forge.example/acme/site/git-upload-pack");
    assert_eq!(sent[1].body, b"0032want abc\n");
    for forwarded in sent.iter() {
        assert_eq!(forwarded.bearer.as_ref().unwrap().bearer(), format!("Bearer {TOKEN}"));
        let names: Vec<&str> = forwarded.headers.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["Git-Protocol", "Content-Type"], "only a fetch's headers go along");
    }
}

#[test]
fn every_other_request_is_refused_and_the_forge_never_sees_it() {
    let recorder = Recorder::new(200);
    let forge = forge(&recorder);
    let write = ("/acme/site/git-upload-pack", None);
    let cases: Vec<(&str, Ask<'_>)> = vec![
        ("another repository on the host", ask("GET", "forge.example", ("/acme/other/info/refs", REFS))),
        ("another owner", ask("GET", "forge.example", ("/other/site/info/refs", REFS))),
        ("a repository whose name starts the same", ask("GET", "forge.example", ("/acme/site2/info/refs", REFS))),
        ("a dot-dot segment", ask("GET", "forge.example", ("/acme/site/../other/info/refs", REFS))),
        ("an encoded dot-dot", ask("GET", "forge.example", ("/acme/site/%2e%2e/other/info/refs", REFS))),
        ("an encoded slash", ask("GET", "forge.example", ("/acme%2Fother/info/refs", REFS))),
        ("an encoded slash in the name", ask("GET", "forge.example", ("/acme/site%2Finfo/refs", REFS))),
        ("a doubled slash", ask("GET", "forge.example", ("//acme/site/info/refs", REFS))),
        ("a trailing path", ask("GET", "forge.example", ("/acme/site/info/refs/extra", REFS))),
        ("a trailing slash", ask("GET", "forge.example", ("/acme/site/info/refs/", REFS))),
        ("a doubled .git", ask("GET", "forge.example", ("/acme/site.git.git/info/refs", REFS))),
        ("upper case in the path", ask("GET", "forge.example", ("/ACME/site/info/refs", REFS))),
        ("the repository itself", ask("GET", "forge.example", ("/acme/site", None))),
        ("the API", ask("GET", "forge.example", ("/api/v1/repos/other/private", None))),
        ("a raw file", ask("GET", "forge.example", ("/acme/site/raw/main/secret", None))),
        (
            "the receive-pack service",
            ask("GET", "forge.example", ("/acme/site/info/refs", Some("service=git-receive-pack"))),
        ),
        ("no service", ask("GET", "forge.example", ("/acme/site/info/refs", None))),
        (
            "an extra parameter",
            ask("GET", "forge.example", ("/acme/site/info/refs", Some("service=git-upload-pack&x=1"))),
        ),
        (
            "an encoded service",
            ask("GET", "forge.example", ("/acme/site/info/refs", Some("service=git-upload-pack%00"))),
        ),
        ("a query on the pack", ask("POST", "forge.example", ("/acme/site/git-upload-pack", Some("a=b")))),
        ("the receive-pack path", ask("POST", "forge.example", ("/acme/site/git-receive-pack", None))),
        ("an upper case host", ask("GET", "Forge.Example", ("/acme/site/info/refs", REFS))),
        ("a host that starts with it", ask("GET", "forge.example.evil.test", ("/acme/site/info/refs", REFS))),
        ("a host that ends with it", ask("GET", "evil.forge.example", ("/acme/site/info/refs", REFS))),
        ("a host with a trailing dot", ask("GET", "forge.example.", ("/acme/site/info/refs", REFS))),
        ("another host", ask("GET", "other.example", ("/acme/site/info/refs", REFS))),
        ("an empty host", ask("GET", "", ("/acme/site/info/refs", REFS))),
        ("a user name", Ask { userinfo: true, ..ask("GET", "forge.example", ("/acme/site/info/refs", REFS)) }),
        ("a port", Ask { port: Some(8443), ..ask("GET", "forge.example", ("/acme/site/info/refs", REFS)) }),
        ("an explicit port", Ask { port: Some(443), ..ask("GET", "forge.example", ("/acme/site/info/refs", REFS)) }),
        ("a PUT of the refs", ask("PUT", "forge.example", ("/acme/site/info/refs", REFS))),
        ("a HEAD of the refs", ask("HEAD", "forge.example", ("/acme/site/info/refs", REFS))),
        ("a POST of the refs", ask("POST", "forge.example", ("/acme/site/info/refs", REFS))),
        ("a GET of the pack", ask("GET", "forge.example", write)),
        ("a lower case method", ask("get", "forge.example", ("/acme/site/info/refs", REFS))),
    ];
    for (what, request) in &cases {
        let refused = pollster::block_on(forge.forward(request, Vec::new()));
        assert!(matches!(refused, Err(Forwarding::Refused(_))), "{what} was not refused");
    }
    assert!(recorder.sent.borrow().is_empty(), "the forge was sent {:?}", recorder.sent.borrow());
}

#[test]
fn a_refusal_is_typed_with_a_fix_and_carries_no_secret() {
    let recorder = Recorder::new(200);
    let forge = forge(&recorder);
    let other = ask("GET", "forge.example", ("/acme/other/info/refs", REFS));
    let Err(Forwarding::Refused(refused)) = pollster::block_on(forge.forward(&other, Vec::new())) else {
        panic!("not refused")
    };
    assert!(matches!(refused, Refused::Path { .. }));
    assert_eq!(Refused::CODE, "build.egress.refused");
    assert!(model::Problem::CODES.contains(&Refused::CODE), "the code is in the catalog");
    assert_eq!(Refused::STATUS, 403);
    let body: serde_json::Value = serde_json::from_slice(&refused.body()).unwrap();
    assert_eq!(body["problem"], "build.egress.refused");
    assert!(body["fields"]["fix"].as_str().unwrap().contains("info/refs"));
    assert!(body["fields"]["reason"].as_str().unwrap().contains("/acme/other/info/refs"));
    assert!(!body.to_string().contains(TOKEN));
    assert_eq!(refused.fields()["code"], "build.egress.refused");
    assert_eq!(format!("{:?}", Credential::new(TOKEN)), "Credential(<redacted>)");
}

#[test]
fn a_redirect_is_refused_and_a_forge_with_no_credential_is_asked_without_one() {
    let recorder = Recorder::new(302);
    let redirected = pollster::block_on(
        forge(&recorder).forward(&ask("GET", "forge.example", ("/acme/site/info/refs", REFS)), Vec::new()),
    );
    assert!(matches!(redirected, Err(Forwarding::Refused(Refused::Redirect { status: 302 }))));

    let open = Recorder::new(200);
    let anonymous = Forge::new(repo(), None, &open);
    pollster::block_on(anonymous.forward(&ask("GET", "forge.example", ("/acme/site/info/refs", REFS)), Vec::new()))
        .unwrap();
    assert!(open.sent.borrow()[0].bearer.is_none());
}

#[test]
fn a_repository_is_a_lower_case_host_and_a_plain_owner_and_name() {
    let repo: Repo = "https://forge.example/acme/site.git".parse().unwrap();
    assert_eq!(repo.to_string(), "https://forge.example/acme/site");
    assert_eq!(
        "https://git.example/group/sub/site".parse::<Repo>().unwrap().to_string(),
        "https://git.example/group/sub/site"
    );
    let refused = [
        ("file:///srv/repo", RepoError::Scheme),
        ("http://forge.example/a/b", RepoError::Scheme),
        ("https://user@forge.example/a/b", RepoError::Authority),
        ("https://forge.example:8443/a/b", RepoError::Authority),
        ("https://forge.example/a/b?x=1", RepoError::Tail),
        ("https://forge.example/a/b#frag", RepoError::Tail),
        ("https://forge.example/a", RepoError::Path { at: 0 }),
        ("https://forge.example/a/../b", RepoError::Path { at: 2 }),
        ("https://forge.example/a/%2e%2e/b", RepoError::Path { at: 2 }),
        ("https://forge.example/a//b", RepoError::Path { at: 2 }),
    ];
    for (text, error) in refused {
        assert_eq!(text.parse::<Repo>().unwrap_err(), error, "{text}");
    }
    assert!(matches!("https://Forge.Example/a/b".parse::<Repo>(), Err(RepoError::Host(_))));
}
