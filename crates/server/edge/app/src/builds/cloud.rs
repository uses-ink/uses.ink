//! The container port over Cloudflare Containers, from inside the build object (decision 0282).
//!
//! The container starts with no internet. Every name the builder may reach is registered with the
//! object's outbound interception, and the handler for each is this Worker's own default
//! entrypoint with props that only code holding `ctx.exports` can set (`egress`, which
//! `super::egress` answers). workers-rs binds neither `interceptOutboundHttp` nor `ctx.exports`,
//! so both go through `js_sys`. This part runs only in the real runtime: the owner's first deploy
//! is its test (`docs/hosted-deploy.md`), and the local runs use the unbuilt builder.

use std::time::Duration;

use build_container::{Body, Containers, Spec};
use futures_util::StreamExt as _;
use worker::js_sys::{Array, Function, Object, Promise, Reflect};
use worker::wasm_bindgen::{JsCast, JsValue};
use worker::wasm_bindgen_futures::JsFuture;
use worker::{ByteStream, Container, ContainerStartupOptions, Delay, Error, Method, RequestInit, State};

/// The port the builder listens on.
const PORT: u16 = 8080;
/// How many times `/health` is asked after the start, 100 ms apart.
const TRIES: u32 = 300;

/// The builder's answer, chunk by chunk.
pub(crate) struct Pump(ByteStream);

impl Body for Pump {
    type Error = Error;

    async fn chunk(&mut self) -> Result<Option<Vec<u8>>, Error> {
        self.0.next().await.transpose()
    }
}

/// The container of one build object.
pub(crate) struct Cloud<'a>(pub(crate) &'a State);

impl Cloud<'_> {
    fn container(&self) -> Result<Container, Error> {
        self.0.container().ok_or_else(|| Error::RustError("this Durable Object has no container".to_owned()))
    }

    /// `ctx.exports.default({ props })`: a loopback to this Worker's own `fetch`.
    fn handler(&self, spec: &Spec) -> Result<JsValue, Error> {
        let exports = Reflect::get(self.0.as_raw(), &"exports".into())?;
        if exports.is_undefined() {
            return Err(Error::RustError(
                "ctx.exports is undefined: the compatibility date is before 2025-11-17".to_owned(),
            ));
        }
        let default: Function = Reflect::get(&exports, &"default".into())?
            .dyn_into()
            .map_err(|found| Error::RustError(format!("ctx.exports.default is not callable: {found:?}")))?;
        let props = Object::new();
        let set = |name: &str, value: JsValue| Reflect::set(&props, &name.into(), &value);
        set("egress", JsValue::TRUE)?;
        set("build", spec.build.to_string().into())?;
        set("tenant", spec.tenant.as_str().into())?;
        set("gateway", spec.gateway.as_str().into())?;
        let forges: Array = spec.forges.iter().map(|host| JsValue::from_str(host.as_str())).collect();
        set("forges", forges.into())?;
        if let Some(repo) = &spec.repo {
            set("repo", repo.to_string().into())?;
        }
        let options = Object::new();
        Reflect::set(&options, &"props".into(), &props)?;
        // not `default.call1(..)`: on an RPC stub `.call` is a remote method name
        Ok(Reflect::apply(&default, &exports, &Array::of1(&options))?)
    }

    /// Registers the handler for each name the builder may reach.
    async fn intercept(&self, container: &Container, spec: &Spec) -> Result<(), Error> {
        let handler = self.handler(spec)?;
        let raw: &JsValue = container.as_ref();
        let http: Function = Reflect::get(raw, &"interceptOutboundHttp".into())?
            .dyn_into()
            .map_err(|_| Error::RustError("container.interceptOutboundHttp is missing in this runtime".to_owned()))?;
        for host in std::iter::once(&spec.gateway).chain(&spec.forges) {
            let promise: Promise = http.call2(raw, &host.as_str().into(), &handler)?.dyn_into()?;
            JsFuture::from(promise).await?;
        }
        Ok(())
    }
}

impl Containers for Cloud<'_> {
    type Error = Error;
    type Body = Pump;

    async fn start(&self, spec: &Spec) -> Result<(), Error> {
        let container = self.container()?;
        if container.running() {
            return Ok(());
        }
        self.intercept(&container, spec).await?;
        let mut options = ContainerStartupOptions::new();
        options.enable_internet(false);
        container.start(Some(options))?;
        let port = container.get_tcp_port(PORT)?;
        for _ in 0..TRIES {
            if matches!(port.fetch("http://container/health", None).await, Ok(answer) if answer.status_code() == 200) {
                return Ok(());
            }
            Delay::from(Duration::from_millis(100)).await;
        }
        Err(Error::RustError(format!("the builder did not answer /health in {TRIES} tries")))
    }

    async fn post(&self, job: Vec<u8>) -> Result<Pump, Error> {
        let port = self.container()?.get_tcp_port(PORT)?;
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_body(Some(worker::js_sys::Uint8Array::from(job.as_slice()).into()));
        let answer = port.fetch("http://container/build", Some(init)).await?;
        if answer.status_code() != 200 {
            return Err(Error::RustError(format!("the builder answered the job with {}", answer.status_code())));
        }
        let mut answer = answer;
        Ok(Pump(answer.stream()?))
    }

    async fn stop(&self) -> Result<(), Error> {
        let container = self.container()?;
        if container.running() {
            container.destroy(None).await?;
        }
        Ok(())
    }
}
