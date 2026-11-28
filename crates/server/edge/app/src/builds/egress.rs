//! What the builder's container may reach (decision 0282): the answer of this Worker to every
//! request the container makes, since it has no internet.
//!
//! A request is the container's when `ctx.props` says so: only code holding `ctx.exports` (the
//! build object) can set them, so a public request cannot. Two kinds of name are answered. The
//! gateway name is the blob store of the build's tenant, served by [`build_container::Gateway`]
//! over R2: the builder never holds R2 credentials, and the tenant is in the props, not in
//! anything it sends. A forge name is forwarded with the token of the Worker's secret
//! `FORGE_TOKEN` added, so the builder never holds a forge credential either. Any other name is
//! refused with `403`.

use blob::Tenant;
use blob_r2::R2;
use build_container::{Call, Gateway, GatewayLimits, Refusal, Reply};
use futures_util::StreamExt as _;
use serde::Deserialize;
use worker::{Context, Env, Fetch, Method, Request, Response, Result};

/// The props the build object puts on the handler.
#[derive(Debug, Deserialize)]
pub(crate) struct Egress {
    #[serde(rename = "egress")]
    marked: bool,
    build: String,
    tenant: String,
    gateway: String,
    forges: Vec<String>,
}

impl Egress {
    /// The props of this request, when it is the container's.
    pub(crate) fn of(ctx: &Context) -> Option<Self> {
        ctx.props::<Self>().ok().filter(|props| props.marked)
    }

    /// Answers one request of the container.
    pub(crate) async fn respond(&self, mut request: Request, env: &Env) -> Result<Response> {
        let url = request.url()?;
        let host = url.host_str().unwrap_or_default().to_owned();
        worker::console_log!("egress build={} {} {}", self.build, request.method(), host);
        if host == self.gateway {
            if url.query().is_some() {
                return Response::error("the gateway takes no query", 404);
            }
            let limit = GatewayLimits::DEFAULT.blob;
            let Some(body) = Self::bounded(&mut request, limit).await? else {
                return Response::error(format!("the blob is over the limit of {limit} bytes"), 413);
            };
            return self.blobs((request.method().as_ref(), url.path(), body), env).await;
        }
        if self.forges.contains(&host) {
            return Self::forge(request, env).await;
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

    async fn blobs(&self, (method, path, body): (&str, &str, Vec<u8>), env: &Env) -> Result<Response> {
        let Ok(tenant) = self.tenant.parse::<Tenant>() else {
            return Response::error("the build's tenant is not a tenant", 500);
        };
        let gateway = Gateway::new(R2::new(env.bucket("BUCKET")?), tenant, GatewayLimits::DEFAULT);
        let reply = match Call::read(method, path, body) {
            Ok(call) => gateway.handle(call).await,
            Err(refusal) => Err(refusal),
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
            Err(refusal) => Self::refused(&refusal),
        }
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

    async fn forge(mut request: Request, env: &Env) -> Result<Response> {
        let Ok(token) = env.secret("FORGE_TOKEN") else {
            return Response::error("no credential is set for forge hosts: the secret FORGE_TOKEN is missing", 403);
        };
        if !matches!(request.method(), Method::Get | Method::Head) {
            return Response::error("a forge is read, never written, from a build", 403);
        }
        request.headers_mut()?.set("authorization", &format!("Bearer {token}"))?;
        Fetch::Request(request).send().await
    }
}
