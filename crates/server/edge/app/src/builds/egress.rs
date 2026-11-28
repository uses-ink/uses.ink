//! What the builder's container may reach (decision 0282): the answer of this Worker to every
//! request the container makes, since it has no internet.
//!
//! A request is the container's when `ctx.props` says so: only code holding `ctx.exports` (the
//! build object) can set them, so a public request cannot. Two kinds of name are answered. The
//! gateway name is the blob store of the build's tenant, served by [`build_container::Gateway`]
//! over R2: the builder never holds R2 credentials, and the tenant is in the props, not in
//! anything it sends. A forge name is the build's own repository (decision 0372): the two requests
//! of a git fetch of it are forwarded with the token of the Worker's secret `FORGE_TOKEN` added,
//! so the builder never holds a forge credential either, and every other path, host and method is
//! refused with `403` and the code `build.egress.refused`, which is in the build's log. Any other
//! name is refused with `403`.

use blob::Tenant;
use blob_r2::R2;
use build::{BuildId, Meter, Over};
use build_container::{
    Answered, Ask, Call, Credential, Forge, Forwarded, Forwarding, Gateway, GatewayLimits, Refusal, Refused, Reply,
    Repo, Upstream,
};
use futures_util::StreamExt as _;
use serde::Deserialize;
use worker::js_sys::Uint8Array;
use worker::{Context, Env, Fetch, Headers, Method, Request, RequestInit, RequestRedirect, Response, Result};

use super::{Note, Stack};

/// The props the build object puts on the handler.
#[derive(Debug, Deserialize)]
pub(crate) struct Egress {
    #[serde(rename = "egress")]
    marked: bool,
    build: String,
    tenant: String,
    gateway: String,
    forges: Vec<String>,
    /// The one repository the build reads, as `https://host/owner/name`.
    #[serde(default)]
    repo: Option<String>,
}

/// The way to a forge from a Worker: a `fetch` that follows no redirect.
struct Fetched;

impl Upstream for Fetched {
    type Reply = Response;
    type Error = worker::Error;

    async fn send(&self, forwarded: Forwarded) -> Result<Answered<Response>> {
        let headers = Headers::new();
        for (name, value) in &forwarded.headers {
            headers.set(name, value)?;
        }
        if let Some(credential) = &forwarded.bearer {
            headers.set("authorization", &credential.bearer())?;
        }
        let method = if forwarded.method == "GET" { Method::Get } else { Method::Post };
        let mut init = RequestInit::new();
        init.with_method(method).with_headers(headers).with_redirect(RequestRedirect::Manual);
        if !forwarded.body.is_empty() {
            init.with_body(Some(Uint8Array::from(forwarded.body.as_slice()).into()));
        }
        let response = Fetch::Request(Request::new_with_init(&forwarded.url, &init)?).send().await?;
        Ok(Answered { status: response.status_code(), reply: response })
    }
}

impl Egress {
    /// The props of this request, when it is the container's.
    pub(crate) fn of(ctx: &Context) -> Option<Self> {
        ctx.props::<Self>().ok().filter(|props| props.marked)
    }

    /// Answers one request of the container.
    pub(crate) async fn respond(&self, request: Request, env: &Env) -> Result<Response> {
        let url = request.url()?;
        let host = url.host_str().unwrap_or_default().to_owned();
        worker::console_log!("egress build={} {} {}", self.build, request.method(), host);
        if host == self.gateway {
            if url.query().is_some() {
                return Response::error("the gateway takes no query", 404);
            }
            return self.blobs(request, url.path(), env).await;
        }
        if self.forges.contains(&host) {
            return self.forge(request, env).await;
        }
        Response::error(format!("egress to {host} is not allowed for build {}\n", self.build), 403)
    }

    /// The body of the container's request, or none when it is over `limit` bytes: the size it
    /// tells is checked before a byte is read, and what it sends is counted as it arrives, so a
    /// builder cannot make the Worker hold more than the gateway would take.
    async fn bounded(request: &mut Request, limit: u64) -> Result<Option<Vec<u8>>> {
        let told = request.headers().get("content-length")?.and_then(|length| length.parse::<u64>().ok());
        if told.is_some_and(|length| length > limit) {
            return Ok(None);
        }
        let mut stream = request.stream()?;
        let mut body = Vec::new();
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk?);
            if u64::try_from(body.len()).unwrap_or(u64::MAX) > limit {
                return Ok(None);
            }
        }
        Ok(Some(body))
    }

    /// A request to the gateway name: a PUT asks the write caps first, everything else is a read.
    async fn blobs(&self, mut request: Request, path: &str, env: &Env) -> Result<Response> {
        let Ok(tenant) = self.tenant.parse::<Tenant>() else {
            return Response::error("the build's tenant is not a tenant", 500);
        };
        let method = request.method().to_string();
        let reply = if method == "PUT" {
            self.put(&mut request, (path, tenant), env).await?
        } else {
            let gateway = Gateway::new(R2::new(env.bucket("BUCKET")?), tenant, GatewayLimits::DEFAULT);
            match Call::read(&method, path, Vec::new()) {
                Ok(call) => gateway.handle(call).await,
                Err(refusal) => Err(refusal),
            }
        };
        match reply {
            Ok(Reply::Stored { created }) => Ok(Response::empty()?.with_status(if created { 201 } else { 200 })),
            Ok(Reply::Found(bytes)) => Response::from_bytes(bytes),
            Ok(Reply::Size(size)) => {
                let mut response = Response::empty()?;
                response.headers_mut().set("content-length", &size.0.to_string())?;
                Ok(response)
            }
            Ok(_) => Response::error("no such blob", 404),
            Err(Refusal::Quota(over)) => self.over(&over, env).await,
            Err(refusal) => Self::refused(&refusal),
        }
    }

    /// A PUT of a blob (decision 0373): the body is cut off as it arrives at the room the build
    /// has left under its cap and its tenant's, and a blob that fits is recorded before it is stored.
    async fn put(
        &self,
        request: &mut Request,
        (path, tenant): (&str, Tenant),
        env: &Env,
    ) -> Result<std::result::Result<Reply, Refusal>> {
        let stack = Stack::of(env).map_err(worker::Error::from)?;
        let build = self.build.parse::<BuildId>().map_err(|error| worker::Error::RustError(error.to_string()))?;
        let meter = Meter::new(&stack.control, stack.settings.allowance, (build, tenant.clone()), stack.millis());
        let gateway = Gateway::gated(R2::new(env.bucket("BUCKET")?), tenant, GatewayLimits::DEFAULT, meter);
        let room = match gateway.room().await {
            Ok(room) => room,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let Some(body) = Self::bounded(request, room.left()).await? else {
            return Ok(Err(gateway.cut(room, room.left().saturating_add(1))));
        };
        match Call::read("PUT", path, body) {
            Ok(call) => Ok(gateway.handle(call).await),
            Err(refusal) => Ok(Err(refusal)),
        }
    }

    /// The answer to a write that would pass a cap, and the event in the build's log.
    async fn over(&self, over: &Over, env: &Env) -> Result<Response> {
        worker::console_error!("egress build={}: {over}", self.build);
        if let Ok(build) = self.build.parse::<BuildId>() {
            Note::new(Over::TAG, over.fields()).tell(env, build).await;
        }
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        Ok(Response::from_bytes(over.body())?.with_status(over.status()).with_headers(headers))
    }

    fn refused(refusal: &Refusal) -> Result<Response> {
        if refusal.status() >= 500 {
            worker::console_error!(
                "gateway: {refusal}: {:?}",
                std::error::Error::source(refusal).map(ToString::to_string)
            );
        }
        Response::error(refusal.to_string(), refusal.status())
    }

    /// A request to a forge name: forwarded when it is a fetch of the build's repository.
    async fn forge(&self, mut request: Request, env: &Env) -> Result<Response> {
        let url = request.url()?;
        let headers: Vec<(String, String)> = request.headers().entries().collect();
        let method = request.method().to_string();
        let Some(body) = Self::bounded(&mut request, GatewayLimits::DEFAULT.blob).await? else {
            return Response::error("the request is over the limit", 413);
        };
        let ask = Ask {
            method: &method,
            host: url.host_str().unwrap_or_default(),
            port: url.port(),
            userinfo: !url.username().is_empty() || url.password().is_some(),
            path: url.path(),
            query: url.query(),
            headers: &headers,
        };
        let Some(repo) = self.repo.as_deref().and_then(|text| text.parse::<Repo>().ok()) else {
            return self.barred(&Refused::Unscoped, env).await;
        };
        // a Worker without the secret asks the forge as the public does
        let credential = env.secret("FORGE_TOKEN").ok().map(|token| Credential::new(token.to_string()));
        match Forge::new(repo, credential, Fetched).forward(&ask, body).await {
            Ok(response) => Ok(response),
            Err(Forwarding::Refused(refused)) => self.barred(&refused, env).await,
            Err(error) => {
                worker::console_error!(
                    "egress build={}: {error}: {:?}",
                    self.build,
                    std::error::Error::source(&error).map(ToString::to_string)
                );
                Response::error("the forge did not answer", 502)
            }
        }
    }

    /// The answer to a request the handler refuses, and the event in the build's log.
    async fn barred(&self, refused: &Refused, env: &Env) -> Result<Response> {
        worker::console_error!("egress build={}: {refused}", self.build);
        if let Ok(build) = self.build.parse::<BuildId>() {
            Note::new(Refused::TAG, refused.fields()).tell(env, build).await;
        }
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        Ok(Response::from_bytes(refused.body())?.with_status(Refused::STATUS).with_headers(headers))
    }
}
