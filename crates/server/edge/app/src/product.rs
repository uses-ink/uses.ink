//! What one isolate holds: the ports on the bindings, the API over them, and the serve path.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use authority_dns_doh::Doh;
use blob_r2::R2;
use control::{Control, Origin};
use db_d1::D1;
use edge::{Edge, Limits};
use edge_api::Limits as Budget;
use edge_worker::{
    Calls, Fetched, Hosting, Kind, Pass, Platform, Post, Remote, Seen, Serve, Sited, Stored, Unready, Unserved, Vars,
    Wired,
};
use queue_cf::{Cf, Queues};
use queue_rows::Local;
use secret_worker::Worker;
use worker::{Context, Env, Request, Response, console_error};

/// The row adapter, shared by every port that reads rows.
type Store = Arc<D1>;

/// The control plane's adapters, one set for the API and the serve path.
type Ports = Arc<(Store, R2, Cf<Store, Queues>, Worker)>;

/// The API over the Worker's ports and the nonce object.
type Answers = Wired<Ports, Remote, Platform, Platform, Doh<Fetched>>;

/// Why a request could not be started: a variable or a binding.
#[derive(Debug)]
pub(crate) enum Unstarted {
    /// A variable is missing or unusable.
    Variables(Unready),
    /// A binding is not declared, or a secret is not set.
    Binding {
        /// Which.
        name: &'static str,
        /// What the platform said.
        source: worker::Error,
    },
    /// The edge refused its own limits.
    Edge(edge::Error),
    /// The sealing key did not read.
    Sealing(secret_worker::Error),
}

impl std::fmt::Display for Unstarted {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Variables(_) => out.write_str("the variables of the Worker are not usable"),
            Self::Binding { name, .. } => write!(out, "the binding {name} is not declared"),
            Self::Edge(_) => out.write_str("the edge's limits are not usable"),
            Self::Sealing(_) => out.write_str("the sealing key is not usable"),
        }
    }
}

impl std::error::Error for Unstarted {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Variables(source) => Some(source),
            Self::Binding { source, .. } => Some(source),
            Self::Edge(source) => Some(source),
            Self::Sealing(source) => Some(source),
        }
    }
}

thread_local! {
    /// The product of this isolate, started by its first request.
    static STARTED: RefCell<Option<Rc<Product>>> = const { RefCell::new(None) };
    /// What this isolate has said of its failures to start.
    static SEEN: Seen = Seen::default();
}

impl Unstarted {
    /// Which part failed, in the words a caller may read.
    const fn kind(&self) -> Kind {
        match self {
            Self::Variables(_) => Kind::Variables,
            Self::Binding { .. } => Kind::Binding,
            Self::Edge(_) => Kind::Limits,
            Self::Sealing(_) => Kind::Sealing,
        }
    }

    /// The answer of an isolate that could not start (decision 0371): `503` with the typed code,
    /// its message and a fix, and no name of a binding or a variable. The whole chain of causes
    /// goes to the Worker's log, once while the failure lasts.
    pub(crate) fn respond(&self) -> worker::Result<Response> {
        let unserved = Unserved::new(self.kind(), self);
        if let Some(line) = SEEN.with(|seen| seen.line(&unserved)) {
            console_error!("{line}");
        }
        Calls::<Answers>::response(&unserved.reply())
    }
}

/// The variables of a Worker's environment: a plain variable, else a secret.
struct Bindings<'a>(&'a Env);

impl Vars for Bindings<'_> {
    fn var(&self, name: &str) -> Option<String> {
        self.0.var(name).or_else(|_| self.0.secret(name)).ok().map(|value| value.to_string())
    }
}

/// An isolate's product.
pub(crate) struct Product {
    api: Calls<Answers>,
    host: String,
    post: Rc<Post>,
    builds: Rc<Pass<Ports, Platform>>,
    serve: Serve<Sited<Ports, Platform>, Stored<R2>>,
}

impl Product {
    /// The binding `name`, or why it is not there.
    fn bound<T>(name: &'static str, found: worker::Result<T>) -> Result<T, Unstarted> {
        found.map_err(|source| Unstarted::Binding { name, source })
    }

    /// The sealing key, and the previous one while a rotation is on: the secret
    /// `SEALING_KEY_PREVIOUS` is set. A secret that is not bound is no rotation; one that is bound
    /// and does not read stops the start, so a row sealed under the old key is never refused for
    /// want of it.
    fn sealing(env: &Env) -> Result<Worker, Unstarted> {
        let current = Worker::from_env(env, Worker::KEY).map_err(Unstarted::Sealing)?;
        if env.secret(Worker::PREVIOUS).is_err() {
            return Ok(current);
        }
        current.rotating(env, Worker::PREVIOUS).map_err(Unstarted::Sealing)
    }

    /// The product of this isolate: started by the first request, kept for the rest.
    pub(crate) fn of(env: &Env) -> Result<Rc<Self>, Unstarted> {
        if let Some(held) = STARTED.with(|started| started.borrow().clone()) {
            return Ok(held);
        }
        let made = Rc::new(Self::start(env)?);
        SEEN.with(Seen::clear);
        STARTED.with(|started| *started.borrow_mut() = Some(Rc::clone(&made)));
        Ok(made)
    }

    /// Starts the product on `env`.
    fn start(env: &Env) -> Result<Self, Unstarted> {
        let hosting = Hosting::read(&Bindings(env)).map_err(Unstarted::Variables)?;
        let db: Store = Arc::new(D1::new(Self::bound("DB", env.d1("DB"))?));
        let queue = Cf::new(Local::new(Arc::clone(&db)), Queues::new(Self::bound("WAKE", env.queue("WAKE"))?));
        let secret = Self::sealing(env)?;
        let bucket = || Self::bound("BUCKET", env.bucket("BUCKET"));
        let ports: Ports = Arc::new((Arc::clone(&db), R2::new(bucket()?), queue, secret));
        let origin: Origin = hosting.origin().clone();
        let nonces = || Ok::<_, Unstarted>(Remote::new(Self::bound("NONCES", env.durable_object("NONCES"))?));
        let (host, limits): (String, Budget) = (hosting.api().to_owned(), hosting.limits());
        let lookup = hosting.lookup();
        let post = Rc::new(Post::new(hosting.entering().mailing(), hosting.entering().outbox().clone()));
        let resolver = Doh::new(Fetched, hosting.resolver());
        let wired = hosting
            .wire((Arc::clone(&ports), db), (nonces()?, nonces()?), (Platform, Platform, resolver))
            .map_err(Unstarted::Variables)?;
        let builds = Rc::new(Pass::new(Control::new(Arc::clone(&ports), origin.clone()), Arc::clone(&ports), Platform));
        let sites = Sited::new(Control::new(ports, origin), Platform, &lookup);
        let edge = Edge::new(sites, Stored::new(R2::new(bucket()?)), Limits::default()).map_err(Unstarted::Edge)?;
        Ok(Self { api: Calls::new(wired, limits), host, post, builds, serve: Serve::new(edge) })
    }

    /// The API's answer to `request`, whatever its path: the builds' routes ask it who may read.
    /// What the API said of a failure to boot goes to the log after the answer is made.
    pub(crate) async fn call(&self, request: &mut Request) -> worker::Result<Response> {
        if self.on_api(request)? {
            let answered = self.api.respond(request).await;
            for line in self.api.api().lines() {
                console_error!("{line}");
            }
            answered
        } else {
            Ok(self.serve.respond(request).await?.response)
        }
    }

    /// Whether `request` is for the API's host.
    fn on_api(&self, request: &Request) -> worker::Result<bool> {
        let url = request.url()?;
        let authority = url.port().map_or_else(
            || url.host_str().unwrap_or_default().to_owned(),
            |port| format!("{}:{port}", url.host_str().unwrap_or_default()),
        );
        Ok(authority == self.host)
    }

    /// Answers `request`: the API on its host, the serve path on every other. What the door put in
    /// the outbox is sent after the answer, kept alive by `context`.
    pub(crate) async fn respond(&self, mut request: Request, context: &Context) -> worker::Result<Response> {
        let url = request.url()?;
        let authority = url.port().map_or_else(
            || url.host_str().unwrap_or_default().to_owned(),
            |port| format!("{}:{port}", url.host_str().unwrap_or_default()),
        );
        if authority == self.host {
            let queues = request.method() == worker::Method::Post && url.path().ends_with("/source");
            let answered = self.api.respond(&mut request).await;
            for line in self.api.api().lines() {
                console_error!("{line}");
            }
            if queues && answered.as_ref().is_ok_and(|reply| reply.status_code() == 201) {
                let builds = Rc::clone(&self.builds);
                context.wait_until(async move {
                    for step in builds.run().await {
                        if let edge_worker::Done::Failed(error) = &step {
                            console_error!("a build step failed: {error}");
                        }
                    }
                });
            }
            if self.post.waiting() {
                let post = Rc::clone(&self.post);
                context.wait_until(async move {
                    post.deliver().await;
                });
            }
            answered
        } else {
            Ok(self.serve.respond(&request).await?.response)
        }
    }
}
