//! What the builder may read of a forge (decision 0372): its own repository, over git's smart
//! HTTP, and nothing else.
//!
//! The egress handler of the Worker holds a forge credential the builder never sees. Without a
//! scope, a builder could ask any path of a listed forge host and be answered with that
//! credential, other tenants' private repositories included. [`Repo`] is the one repository of the
//! job, [`Repo::check`] is the whole of what is allowed of it, and [`Forge`] forwards a request
//! only after the check, so a refused request never meets the credential.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use crate::{Host, HostError};

/// A credential for a forge. It prints as `Credential(<redacted>)`, so a log or a failed test
/// never holds it.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    /// The credential `secret`.
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    /// The value of the `Authorization` header it makes.
    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.0)
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Credential(<redacted>)")
    }
}

/// Why text is no repository a build may read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RepoError {
    /// The address is not `https://`.
    Scheme,
    /// The host is not a lower-case name.
    Host(HostError),
    /// The authority holds a user name or a port.
    Authority,
    /// A query or a fragment.
    Tail,
    /// The path is not at least two plain segments (`owner/name`), at this byte offset.
    Path {
        /// The byte offset in the path.
        at: usize,
    },
}

impl fmt::Display for RepoError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scheme => out.write_str("a repository a build reads is at an `https://` address"),
            Self::Host(_) => out.write_str("the repository's host is not a lower-case name"),
            Self::Authority => out.write_str("the repository's address has a user name or a port"),
            Self::Tail => out.write_str("the repository's address has a query or a fragment"),
            Self::Path { at } => write!(out, "byte {at} of the repository's path is not `owner/name` of plain names"),
        }
    }
}

impl Error for RepoError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Host(source) => Some(source),
            _ => None,
        }
    }
}

/// The one repository a build reads: a host and a path of at least two plain segments, as the
/// site's source wrote them, without a trailing `.git`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    host: Host,
    path: String,
}

impl Repo {
    /// The host.
    pub const fn host(&self) -> &Host {
        &self.host
    }

    /// Whether `segment` is a plain name: letters, digits and `-`, `_`, `.`, and not a dot segment.
    fn plain(segment: &str) -> bool {
        let chars = segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        chars && !segment.is_empty() && segment != "." && segment != ".."
    }
}

impl FromStr for Repo {
    type Err = RepoError;

    fn from_str(text: &str) -> Result<Self, RepoError> {
        let rest = text.strip_prefix("https://").ok_or(RepoError::Scheme)?;
        if rest.contains(['?', '#']) {
            return Err(RepoError::Tail);
        }
        let (authority, path) = rest.split_once('/').ok_or(RepoError::Path { at: 0 })?;
        if authority.contains(['@', ':']) {
            return Err(RepoError::Authority);
        }
        let host = authority.parse::<Host>().map_err(RepoError::Host)?;
        let path = path.strip_suffix('/').unwrap_or(path);
        let path = path.strip_suffix(".git").unwrap_or(path);
        let mut at = 0;
        let mut segments = 0;
        for segment in path.split('/') {
            if !Self::plain(segment) {
                return Err(RepoError::Path { at });
            }
            at += segment.len() + 1;
            segments += 1;
        }
        if segments < 2 {
            return Err(RepoError::Path { at: 0 });
        }
        Ok(Self { host, path: path.to_owned() })
    }
}

impl fmt::Display for Repo {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "https://{}/{}", self.host, self.path)
    }
}

/// A request of the builder to a forge, as far as the handler can tell it: the parts of its URL as
/// the platform parsed them, not as the builder wrote them. The check does not trust the parse:
/// it compares each part exactly, so a path the parser normalized is judged as it now reads.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    /// The method, in capitals.
    pub method: &'a str,
    /// The host, as written in the URL.
    pub host: &'a str,
    /// The port, when the URL names one that is not the scheme's.
    pub port: Option<u16>,
    /// Whether the URL has a user name or a password.
    pub userinfo: bool,
    /// The path.
    pub path: &'a str,
    /// The query, without the `?`.
    pub query: Option<&'a str>,
    /// The headers the builder sent.
    pub headers: &'a [(String, String)],
}

/// The two requests of a fetch over git's smart HTTP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Smart {
    /// `GET <repo>/info/refs?service=git-upload-pack`: the refs.
    Refs,
    /// `POST <repo>/git-upload-pack`: the pack.
    Pack,
}

/// Why a request of the builder was not forwarded. Every one is the code [`Refused::CODE`], with a
/// fix; none is a failure of the forge.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refused {
    /// The job names no repository, so a forge has nothing to answer.
    Unscoped,
    /// A user name or a password in the URL.
    Userinfo,
    /// A port.
    Port {
        /// The port.
        asked: u16,
    },
    /// A host that is not the repository's, compared exactly.
    Host {
        /// What was asked, cut to a length that can be shown.
        asked: String,
    },
    /// A path that is not the repository's `info/refs` or `git-upload-pack`.
    Path {
        /// What was asked, cut to a length that can be shown.
        asked: String,
    },
    /// A query other than `service=git-upload-pack` on the refs, or any query on the pack.
    Query {
        /// What was asked, cut to a length that can be shown.
        asked: String,
    },
    /// A method the path does not take.
    Method {
        /// What was asked.
        asked: String,
    },
    /// The forge answered with a redirect, which a build never follows.
    Redirect {
        /// The status.
        status: u16,
    },
}

impl Refused {
    /// The code of the catalog.
    pub const CODE: &'static str = "build.egress.refused";
    /// The tag of the event the refusal is in the build's log as.
    pub const TAG: &'static str = "egress-refused";
    /// The longest value shown in a refusal.
    const SHOWN: usize = 120;

    fn shown(text: &str) -> String {
        text.chars().take(Self::SHOWN).collect()
    }

    /// The HTTP status of the answer to the builder.
    pub const STATUS: u16 = 403;

    /// What was refused, in a sentence that names what the builder asked and no secret.
    pub fn reason(&self) -> String {
        match self {
            Self::Unscoped => "the job names no repository to read".to_owned(),
            Self::Userinfo => "the request has a user name or a password".to_owned(),
            Self::Port { asked } => format!("the request names the port {asked}"),
            Self::Host { asked } => format!("the host {asked} is not the build's repository host"),
            Self::Path { asked } => format!("the path {asked} is not git's smart HTTP of the build's repository"),
            Self::Query { asked } => format!("the query {asked} is not the one a fetch makes"),
            Self::Method { asked } => format!("the method {asked} is not one a fetch makes there"),
            Self::Redirect { status } => format!("the forge answered with the redirect {status}"),
        }
    }

    /// What to do, which every answer carries.
    pub const FIX: &'static str = "a build may only fetch its own repository: `GET <repo>/info/refs?service=git-upload-pack` and `POST <repo>/git-upload-pack` on its host";

    /// The fields of the event in the build's log, as it is written there.
    pub fn fields(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut fields = serde_json::Map::new();
        fields.insert("code".to_owned(), Self::CODE.into());
        fields.insert("reason".to_owned(), self.reason().into());
        fields.insert("fix".to_owned(), Self::FIX.into());
        fields
    }

    /// The body of the answer: the API's problem shape, as JSON.
    pub fn body(&self) -> Vec<u8> {
        let problem = serde_json::json!({
            "problem": Self::CODE,
            "message": self.reason(),
            "causes": [],
            "fields": { "reason": self.reason(), "fix": Self::FIX },
        });
        serde_json::to_vec(&problem).unwrap_or_default()
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}: {}", Self::CODE, self.reason())
    }
}

impl Error for Refused {}

impl Repo {
    /// The endpoint a path ends in, after the repository's own path with or without `.git`.
    fn endpoint<'a>(&self, path: &'a str) -> Option<&'a str> {
        let rest = path.strip_prefix('/')?.strip_prefix(self.path.as_str())?;
        let rest = rest.strip_prefix(".git").unwrap_or(rest);
        matches!(rest, "/info/refs" | "/git-upload-pack").then_some(rest)
    }

    /// Whether `ask` is a request a fetch of this repository makes, or why it is not. The whole
    /// of what is allowed: the exact host, no user name and no port, the path of this repository
    /// (with or without `.git`) and one of the two smart HTTP requests with the exact method and
    /// query.
    pub fn check(&self, ask: &Ask<'_>) -> Result<Smart, Refused> {
        if ask.userinfo {
            return Err(Refused::Userinfo);
        }
        if let Some(asked) = ask.port {
            return Err(Refused::Port { asked });
        }
        if ask.host != self.host.as_str() {
            return Err(Refused::Host { asked: Refused::shown(ask.host) });
        }
        let query = || Refused::Query { asked: Refused::shown(ask.query.unwrap_or_default()) };
        let method = || Refused::Method { asked: Refused::shown(ask.method) };
        match self.endpoint(ask.path) {
            Some("/info/refs") if ask.method != "GET" => Err(method()),
            Some("/info/refs") if ask.query != Some("service=git-upload-pack") => Err(query()),
            Some("/info/refs") => Ok(Smart::Refs),
            Some(_) if ask.method != "POST" => Err(method()),
            Some(_) if ask.query.is_some() => Err(query()),
            Some(_) => Ok(Smart::Pack),
            None => Err(Refused::Path { asked: Refused::shown(ask.path) }),
        }
    }
}

/// A request that passed the check, as it is sent to the forge: built from the checked parts, not
/// from the builder's request, so nothing the builder wrote beyond them goes along.
#[derive(Debug)]
pub struct Forwarded {
    /// The method.
    pub method: &'static str,
    /// The URL: `https`, the repository's host, the checked path and query.
    pub url: String,
    /// The headers a fetch needs, of the builder's.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
    /// The credential, which only a request that passed the check carries.
    pub bearer: Option<Credential>,
}

/// What the forge said.
#[derive(Debug)]
pub struct Answered<R> {
    /// The status.
    pub status: u16,
    /// The answer, as the transport holds it (a stream, on a Worker).
    pub reply: R,
}

/// The way to a forge: a `fetch` on a Worker, a recorder in a test. It must not follow a redirect.
#[expect(async_fn_in_trait, reason = "a Worker's futures are not Send")]
pub trait Upstream {
    /// The answer, as the transport holds it.
    type Reply;
    /// The transport's own error.
    type Error: Error + 'static;

    /// Sends `forwarded` and says what came back.
    async fn send(&self, forwarded: Forwarded) -> Result<Answered<Self::Reply>, Self::Error>;
}

/// Why a request of the builder did not get an answer of the forge.
#[derive(Debug)]
#[non_exhaustive]
pub enum Forwarding<E> {
    /// It was refused, and the forge never saw it.
    Refused(Refused),
    /// The transport failed.
    Upstream(E),
}

impl<E> fmt::Display for Forwarding<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refused) => refused.fmt(out),
            Self::Upstream(_) => out.write_str("the forge did not answer"),
        }
    }
}

impl<E: Error + 'static> Error for Forwarding<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Refused(source) => Some(source),
            Self::Upstream(source) => Some(source),
        }
    }
}

/// The forge, as one build may reach it: its repository, the credential for it, and the way to it.
/// The credential is one for every repository today; a [`Credential`] chosen per repository claim
/// is the next step (decision 0372), and this is where it is chosen.
#[derive(Debug)]
pub struct Forge<U> {
    repo: Repo,
    credential: Option<Credential>,
    upstream: U,
}

impl<U: Upstream> Forge<U> {
    /// The headers of the builder that a fetch needs: not its `Authorization`, its cookies or its
    /// `Host`.
    const KEPT: [&'static str; 5] = ["accept", "content-encoding", "content-type", "git-protocol", "user-agent"];

    /// A forge for `repo`, answered through `upstream` with `credential` when there is one.
    pub const fn new(repo: Repo, credential: Option<Credential>, upstream: U) -> Self {
        Self { repo, credential, upstream }
    }

    /// The repository.
    pub const fn repo(&self) -> &Repo {
        &self.repo
    }

    /// Forwards `ask` with `body` when it is a fetch of the repository, with the credential, and
    /// answers what the forge said. A redirect is refused, not followed.
    pub async fn forward(&self, ask: &Ask<'_>, body: Vec<u8>) -> Result<U::Reply, Forwarding<U::Error>> {
        let smart = self.repo.check(ask).map_err(Forwarding::Refused)?;
        let query = ask.query.map_or_default(|query| format!("?{query}"));
        let forwarded = Forwarded {
            method: if smart == Smart::Refs { "GET" } else { "POST" },
            url: format!("https://{}{}{query}", self.repo.host, ask.path),
            headers: ask
                .headers
                .iter()
                .filter(|(name, _)| Self::KEPT.contains(&name.to_ascii_lowercase().as_str()))
                .cloned()
                .collect(),
            body,
            bearer: self.credential.clone(),
        };
        let answered = self.upstream.send(forwarded).await.map_err(Forwarding::Upstream)?;
        match answered.status {
            300..=399 => Err(Forwarding::Refused(Refused::Redirect { status: answered.status })),
            _ => Ok(answered.reply),
        }
    }
}
