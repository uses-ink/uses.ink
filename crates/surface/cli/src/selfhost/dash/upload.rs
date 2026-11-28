//! A folder sent from a page of the dashboard, by a session (decision 0330).
//!
//! The API takes a folder only from a signed key, and reads no cookie. A person in a browser has
//! a session and no key, so the dashboard has three routes of its own below `/{handle}/upload`:
//! the script's tree and its batches of blobs, and the plain form's zip. Each goes through
//! [`Sources`], the code `POST` and `PUT` of `/v1/sites/{site}/source` run, so the budgets, the
//! checks of every blob against its name and the build are the same ones. What is new is only who
//! may call: the origin of a post is already checked by the page (`Hosted::page`), the session
//! names the account, and the site must be that account's. Nothing is signed and nothing in the
//! browser holds a key.

use std::collections::BTreeMap;

use clock::{Clock as _, System};
use control::{AccountKind, Id};
use edge_api::archive::{Multipart, Zip};
use edge_api::view::Problem;
use edge_api::{
    Answers, Fault, Header, Media, Payload, Posted, Probed, Reply, Request, Sourced, Sources, Started, Status,
};
use web::{Cause, Failure, Frame};

use crate::selfhost::dash::Hosted;
use crate::selfhost::dash::browser::Browser;
use crate::selfhost::dash::said::Said;
use crate::selfhost::product::Ports;

/// Why a folder was not taken, before it is turned into the answer its route gives.
#[derive(Debug)]
enum Refused {
    /// Nobody is signed in.
    Out,
    /// The dashboard's own check of the session or the site failed.
    Page(Failure),
    /// The shared upload code refused or failed.
    Fault(Box<Fault<Ports>>),
}

impl Refused {
    /// The shared code's refusal, boxed: it is large and the rest of the enum is not.
    fn fault(fault: Fault<Ports>) -> Self {
        Self::Fault(Box::new(fault))
    }
}

/// One request that sends a folder.
#[derive(Debug)]
pub(super) struct Folder<'a, A> {
    pub(super) browser: &'a Browser<'a, A>,
    pub(super) posted: Posted,
    pub(super) request: &'a Request,
}

impl<A: Answers> Folder<'_, A> {
    /// Who is sending, whose site it is, and what it comes to.
    async fn run(&self) -> Result<Reply, Refused> {
        let body = match &self.request.body {
            Payload::Whole(bytes) => bytes.as_slice(),
            Payload::Over { limit } => return Err(Refused::fault(Fault::Large { limit: *limit })),
            other => {
                let failure = Failure::Auth {
                    status: web::Status::BadRequest,
                    problem: "body.too-large".to_owned(),
                    source: Cause::of(&Said::over(other)),
                };
                return Err(Refused::Page(failure));
            }
        };
        let who: Id<AccountKind> = self.browser.who().await.map_err(Refused::Page)?.ok_or(Refused::Out)?;
        let site = self.browser.owned(who, self.posted.handle()).await.map_err(Refused::Page)?;
        let pages = self.browser.pages;
        let sources = Sources::new(&pages.control, &pages.limits);
        let started = Started { id: Browser::<'_, A>::draw().map_err(Refused::Page)?, at: System.now() };
        match &self.posted {
            Posted::Tree(_) => {
                let probed = sources.probe(&site, started, body).await.map_err(Refused::fault)?;
                Self::json(Self::created(&probed), &probed)
            }
            Posted::Blobs(_) => {
                let stored = sources.parts(&site, body).await.map_err(Refused::fault)?;
                Self::json(Status::Ok, &stored)
            }
            Posted::Zip(handle) => {
                let file = Multipart::new(body).file().map_err(|error| Self::source(Sourced::Form(error)))?;
                let files = Zip::new(file, &pages.limits.parts()).read();
                let files = files.map_err(|error| Self::source(Sourced::Zip(error)))?;
                sources.whole(&site, started, &files).await.map_err(Refused::fault)?;
                Ok(Self::to(&format!("/{handle}/deploys")))
            }
        }
    }

    /// A refusal of the upload code, as the shared fault.
    fn source(refused: Sourced) -> Refused {
        Refused::fault(Fault::Source(refused))
    }

    /// The status a probe is answered with: created when a build is queued.
    const fn created(probed: &Probed) -> Status {
        match probed {
            Probed::Queued { .. } => Status::Created,
            _ => Status::Ok,
        }
    }

    /// A JSON answer that is never kept.
    fn json(status: Status, value: &impl serde::Serialize) -> Result<Reply, Refused> {
        let body = serde_json::to_vec(value).map_err(|source| Refused::Page(Said::unread(&source)))?;
        let mut reply = Reply::new(status, Media::Json, body);
        reply.headers.push(Header { name: "cache-control", value: "no-store".to_owned() });
        Ok(reply)
    }

    /// A redirect to `path`, after the form is taken.
    fn to(path: &str) -> Reply {
        let mut reply = Reply::new(Status::SeeOther, Media::Empty, Vec::new());
        reply.headers.push(Header { name: "cache-control", value: "no-store".to_owned() });
        reply.headers.push(Header { name: "location", value: path.to_owned() });
        reply
    }

    /// What a refusal is answered with: a page for the form, a problem document for the script.
    pub(super) async fn answer(&self) -> Reply {
        let outcome = self.run().await;
        let cookie = self.browser.cookie.take();
        let refused = match outcome {
            Ok(mut reply) => {
                reply.cookie = cookie;
                return reply;
            }
            Err(refused) => refused,
        };
        if matches!(self.posted, Posted::Zip(_)) {
            let failure = match refused {
                Refused::Out => Failure::SignedOut,
                Refused::Page(failure) => failure,
                Refused::Fault(fault) => Self::sent(&fault),
            };
            return Hosted::<A>::convert(web::Dashboard::<Browser<'_, A>>::failed(Frame::elsewhere(), failure), cookie)
                .await;
        }
        let mut reply = Self::problem(&refused);
        reply.cookie = cookie;
        reply
    }

    /// A fault of the shared upload code, as the page that tells it.
    fn sent(fault: &Fault<Ports>) -> Failure {
        let status = Said::status(fault.status());
        Failure::Sent { status, problem: fault.name().to_owned(), source: Cause::of(fault) }
    }

    /// A refusal as the problem document every API refusal is.
    fn problem(refused: &Refused) -> Reply {
        let (status, name, message) = match refused {
            Refused::Out => (
                Status::Unauthorized,
                "unauthorized",
                "sign in on the dashboard: this route reads the session cookie".to_owned(),
            ),
            Refused::Page(failure) => (Said::status_of(failure.status()), failure.code().name(), failure.to_string()),
            Refused::Fault(fault) => return fault.reply(),
        };
        let problem = Problem { problem: name, message, causes: Vec::new(), fields: BTreeMap::new() };
        let body = serde_json::to_vec(&problem).unwrap_or_default();
        Reply::new(status, Media::Json, body)
    }
}

impl<A: Answers> Hosted<A> {
    /// A request that sends a folder: answered by [`Folder`] and never rendered by the dashboard.
    pub(super) async fn folder(&self, request: &Request, posted: Posted) -> Reply {
        let browser = Browser { pages: &self.pages, api: &self.api, request, cookie: std::cell::RefCell::new(None) };
        Folder { browser: &browser, posted, request }.answer().await
    }
}
