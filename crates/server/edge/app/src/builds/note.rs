//! What the egress handler tells the build object (decision 0372): the handler runs apart from
//! the build, so a refusal or a cut-off it makes is an event of the build's log only if it is
//! told to the object that owns the log, which keeps it in the live log and in the settled one.

use build::{BuildId, Event, Relayed, Tag, TagError};
use serde::{Deserialize, Serialize};
use worker::{Env, Method, Request, RequestInit};

use super::Stack;

/// An event the handler tells, as the object receives it.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Note {
    tag: String,
    fields: serde_json::Map<String, serde_json::Value>,
}

impl Note {
    /// The note of an event called `tag` with `fields`.
    pub(crate) fn new(tag: &str, fields: serde_json::Map<String, serde_json::Value>) -> Self {
        Self { tag: tag.to_owned(), fields }
    }

    /// The event this note is in the log.
    pub(crate) fn event(self) -> Result<Event, TagError> {
        Ok(Event::Relayed(Relayed { was: self.tag.parse::<Tag>()?, body: self.fields }))
    }

    /// Tells the object of the handle that owns `build`. A failure to tell is logged and is not
    /// the builder's: it is answered what it asked, whether or not the log has the event.
    pub(crate) async fn tell(&self, env: &Env, build: BuildId) {
        if let Err(error) = self.send(env, build).await {
            worker::console_error!("build {build}: the egress handler could not tell the object {}: {error}", self.tag);
        }
    }

    async fn send(&self, env: &Env, build: BuildId) -> worker::Result<()> {
        let stack = Stack::of(env).map_err(worker::Error::from)?;
        let job = stack.control.job(build).await.map_err(|error| worker::Error::RustError(error.to_string()))?;
        let job = job.ok_or_else(|| worker::Error::RustError("the build has no job".to_owned()))?;
        let site = stack.control.site(job.site).await.map_err(|error| worker::Error::RustError(error.to_string()))?;
        let stub = env.durable_object("BUILDS")?.get_by_name(site.handle.as_ref())?;
        let body = serde_json::to_string(self).map_err(|error| worker::Error::RustError(error.to_string()))?;
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_body(Some(body.into()));
        let url = format!("https://builds.invalid/note?build={build}");
        let answer = stub.fetch_with_request(Request::new_with_init(&url, &init)?).await?;
        match answer.status_code() {
            200..=299 => Ok(()),
            other => Err(worker::Error::RustError(format!("the object answered {other}"))),
        }
    }
}
