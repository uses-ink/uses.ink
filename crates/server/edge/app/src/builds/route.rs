//! `GET /v1/builds/{build}/log`: the live log of a build that runs.
//!
//! The API answers first and decides who may read: it checks the signature and the right on the
//! build's own site, answers `200` with the stored log once the build ended, and `202` with
//! nothing while it runs. Only that `202` is taken over here: the handle's build object is asked
//! for a page of its ring from the cursor `?from=`, in the NDJSON the stored log is written in,
//! with `Ink-Log-Next` for the cursor to ask with next and `Ink-Log-Ended` to stop at. A cursor
//! older than the ring answers `410` and names the oldest event kept; an object with no live log
//! of the build answers the stored one, or `404`. A client follows the log by asking again.

use build::BuildId;
use worker::{Env, Method, Request, RequestInit, Response, Result};

use super::Stack;
use crate::product::Product;

/// A request for the live log of a build.
pub(crate) struct Live {
    build: BuildId,
}

impl Live {
    /// The request's path, when it is the live log of a build.
    pub(crate) fn of(request: &Request) -> Option<Self> {
        let url = request.url().ok()?;
        let parts: Vec<&str> = url.path().trim_end_matches('/').split('/').skip(1).collect();
        match (request.method(), parts.as_slice()) {
            (Method::Get, ["v1", "builds", build, "log"]) => build.parse().ok().map(|build| Self { build }),
            _ => None,
        }
    }

    /// Answers: the API's answer, unless it says the build runs, then the object's page.
    pub(crate) async fn respond(&self, product: &Product, env: &Env, mut request: Request) -> Result<Response> {
        let from = request.url()?.query_pairs().find(|(key, _)| key == "from").map(|(_, value)| value.into_owned());
        let answered = product.call(&mut request).await?;
        if answered.status_code() != 202 {
            return Ok(answered);
        }
        let stack = Stack::of(env).map_err(worker::Error::from)?;
        let job = stack.control.job(self.build).await.map_err(|error| worker::Error::RustError(error.to_string()))?;
        let site = match job {
            Some(job) => {
                stack.control.site(job.site).await.map_err(|error| worker::Error::RustError(error.to_string()))?
            }
            None => return Response::error("no such build", 404),
        };
        let stub = env.durable_object("BUILDS")?.get_by_name(site.handle.as_ref())?;
        let mut url = format!("https://builds.invalid/log?build={}", self.build);
        if let Some(from) = from {
            url.push_str("&from=");
            url.push_str(&from);
        }
        let mut init = RequestInit::new();
        init.with_method(Method::Get);
        let page = stub.fetch_with_request(Request::new_with_init(&url, &init)?).await?;
        if page.status_code() == 404 {
            return self.stored(&stack).await;
        }
        Ok(page)
    }

    /// The stored log, for a build this object holds no live log of.
    async fn stored(&self, stack: &Stack) -> Result<Response> {
        let job = stack.control.job(self.build).await.map_err(|error| worker::Error::RustError(error.to_string()))?;
        let log = match job {
            Some(job) => stack
                .control
                .build_log(job.site, self.build)
                .await
                .map_err(|error| worker::Error::RustError(error.to_string()))?,
            None => None,
        };
        match log {
            Some(body) => {
                let mut response = Response::from_bytes(body)?;
                response.headers_mut().set("content-type", "application/x-ndjson")?;
                Ok(response)
            }
            None => Response::error("the build has written no log yet", 404),
        }
    }
}
