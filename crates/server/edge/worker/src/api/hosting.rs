//! The API as the Worker runs it: what its variables say, and the one value that answers
//! requests over the ports a Worker has.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fmt;

use authority_dns::Resolver;
use authority_forge::Limits as Forges;
use clock::{Clock, Draw};
use control::passkeys::Registry;
use control::{AccountKind, Control, Id, NewAccount, Origin, Ports, Refusal};
use db::Db;
use edge_api::{
    Answers, Api, Ceremonies, Door, Enrol, Hooks, Limits, Nonces, Reply, Request, Routed, Signatures, Signing,
    Webauthn, Window,
};
use edge_control::Settings as Lookup;
use jiff::Timestamp;
use sig::Audience;
use watch::Previews;

use crate::api::entry::Entering;
use crate::api::keying::Keying;
use crate::api::reading::Reading;
use crate::api::{Gate, Kind, Pinned, Seen, Unserved};

/// Where a Worker's variables are read from.
pub trait Vars {
    /// The value of `name`, or none when it is not set.
    fn var(&self, name: &str) -> Option<String>;
}

/// Why the API could not be set up from the variables.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unready {
    /// A variable the Worker cannot run without is not set.
    Missing {
        /// Its name.
        name: &'static str,
    },
    /// A variable is set to something that is not usable.
    Invalid {
        /// Its name.
        name: &'static str,
        /// Why.
        source: Box<dyn Error + Send + Sync>,
    },
}

impl Unready {
    /// The error of a variable `name` that did not read, for `map_err`.
    pub(crate) fn invalid<E: Error + Send + Sync + 'static>(name: &'static str) -> impl FnOnce(E) -> Self {
        move |source| Self::Invalid { name, source: Box::new(source) }
    }
}

impl fmt::Display for Unready {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { name } => write!(out, "the variable {name} is not set"),
            Self::Invalid { name, .. } => write!(out, "the variable {name} is not usable"),
        }
    }
}

impl Error for Unready {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Missing { .. } => None,
            Self::Invalid { source, .. } => Some(source.as_ref()),
        }
    }
}

/// What the Worker's variables say about its API.
#[derive(Debug)]
pub struct Hosting {
    origin: Origin,
    api: String,
    audience: Audience,
    operators: Pinned,
    limits: Limits,
    window: Window,
    lookup: Lookup,
    entering: Entering,
    keying: Keying,
    resolver: String,
}

impl Hosting {
    /// The account an operator's key signs in as: one fixed id, since a Worker has one operator.
    const OWNER: [u8; 16] = *b"ink-host-owner\0\0";

    /// The DNS-over-HTTPS server that reads the proof records of custom domains when `RESOLVER_URL`
    /// names none (decision 0275).
    pub const RESOLVER: &'static str = "https://cloudflare-dns.com/dns-query";

    /// The variables, by name: `ORIGIN` (where sites are served, such as `https://uses.ink`),
    /// `API_HOST` (the host that answers the API, with its port when it has one), `AUDIENCE`
    /// (what signatures are made for, `API_HOST` when it is not set), `OPERATOR_KEYS` (the text of
    /// the operator's keys file), and the limits `API_BODY`, `UPLOAD_BYTES`, `UPLOAD_FILES`,
    /// `UPLOAD_FILE`, `UPLOAD_TREE`, `UPLOAD_PART` and `EXPORT_BYTES`, and `AUTH_SKEW` (the seconds a signature may be off by),
    /// and the variables of the door and its mail, which `Entering` lists, and of keys, which `Keying` lists, and `RESOLVER_URL` (the DNS-over-HTTPS server that reads proof records).
    pub fn read(vars: &impl Vars) -> Result<Self, Unready> {
        let reading = Reading(vars);
        let site = reading.text("ORIGIN")?;
        let url = model::ExternalUrl::parse(site.clone()).map_err(Unready::invalid("ORIGIN"))?;
        let origin = Origin::try_from(&url).map_err(Unready::invalid("ORIGIN"))?;
        let api = reading.text("API_HOST")?;
        let audience = Audience::parse(&vars.var("AUDIENCE").unwrap_or_else(|| api.clone()))
            .map_err(Unready::invalid("AUDIENCE"))?;
        let operators = Pinned::read(&vars.var("OPERATOR_KEYS").unwrap_or_default());
        let limits = Self::ceilings(&reading)?;
        let window = Self::skew(vars)?;
        let lookup = Self::lookup_of(&reading)?;
        let entering = Entering::read(&reading, &site, &api)?;
        let keying = Keying::read(&reading)?;
        let resolver = reading.optional("RESOLVER_URL").unwrap_or_else(|| Self::RESOLVER.to_owned());
        Ok(Self { origin, api, audience, operators, limits, window, lookup, entering, keying, resolver })
    }

    /// The lookup of the serve path: `LOOKUP_TTL` seconds a live deploy is remembered (ten when it
    /// is not set; zero asks the control plane every time, so a suspension applies at once).
    fn lookup_of(reading: &Reading<'_, impl Vars>) -> Result<Lookup, Unready> {
        let mut lookup = Lookup::default();
        if let Some(seconds) = reading.number("LOOKUP_TTL")? {
            lookup.ttl = std::time::Duration::from_secs(seconds);
        }
        Ok(lookup)
    }

    /// How the serve path remembers what it looked up.
    pub const fn lookup(&self) -> Lookup {
        self.lookup
    }

    /// The seconds a signature may be off by, from `AUTH_SKEW`: the window of the signatures and of
    /// the nonce objects, which must be the same number.
    pub fn skew(vars: &impl Vars) -> Result<Window, Unready> {
        Reading(vars)
            .number("AUTH_SKEW")?
            .map_or(Ok(Window::DEFAULT), Window::new)
            .map_err(Unready::invalid("AUTH_SKEW"))
    }

    /// The limits of a Worker, which holds a request in memory: below the self-host's, and the
    /// operator's variables over them.
    fn ceilings(reading: &Reading<'_, impl Vars>) -> Result<Limits, Unready> {
        const MIB: u64 = 1024 * 1024;
        let mut limits =
            Limits { archive: 32 * MIB, file: 25 * MIB, part: 16 * MIB, export: 32 * MIB, ..Limits::default() };
        let fields = [
            ("API_BODY", &mut limits.body),
            ("UPLOAD_BYTES", &mut limits.archive),
            ("UPLOAD_FILES", &mut limits.files),
            ("UPLOAD_FILE", &mut limits.file),
            ("UPLOAD_TREE", &mut limits.tree),
            ("UPLOAD_PART", &mut limits.part),
            ("EXPORT_BYTES", &mut limits.export),
        ];
        for (name, field) in fields {
            if let Some(number) = reading.number(name)? {
                *field = number;
            }
        }
        Ok(limits)
    }

    /// The host that answers the API, as the request names it.
    pub fn api(&self) -> &str {
        &self.api
    }

    /// Where sites are served.
    pub const fn origin(&self) -> &Origin {
        &self.origin
    }

    /// What an upload and a body may cost.
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// The URL of the DNS-over-HTTPS server that reads proof records.
    pub fn resolver(&self) -> &str {
        &self.resolver
    }

    /// What keys and their enrolment are set by.
    pub const fn keying(&self) -> &Keying {
        &self.keying
    }

    /// What signing in is set by, and where its mail goes.
    pub const fn entering(&self) -> &Entering {
        &self.entering
    }

    /// The operator's keys.
    pub const fn operators(&self) -> &Pinned {
        &self.operators
    }

    /// The API over `ports`, whose rows are `db`, remembering signatures in `nonces` (one store
    /// for the API's, one for the webhooks') and reading time and randomness from `clocks`, whose
    /// third part is the resolver that reads the proof records of custom domains.
    pub fn wire<P, N, K, D, R>(
        self,
        stores: (P, P::Db),
        nonces: (N, N),
        clocks: (K, D, R),
    ) -> Result<Wired<P, N, K, D, R>, Unready>
    where
        P: Ports + Clone + 'static,
        P::Db: Db + Clone,
        N: Nonces,
        K: Clock + Clone,
        D: Draw + Clone,
        R: Resolver,
    {
        let (ports, db) = stores;
        let (clock, draw, resolver) = clocks;
        let clocks = (clock, draw);
        let owner: Id<AccountKind> = Id::from_bytes(Self::OWNER);
        let control = || Control::new(ports.clone(), self.origin.clone());
        let enrol = Enrol::new(db.clone(), self.keying.settings(), self.keying.closing());
        let mut signing = Signing::new(self.audience, owner);
        signing.window = self.window;
        // the nonce store outlives an isolate and keeps the barrier of the boot rule itself
        let signatures =
            Signatures::with_nonces(enrol.keys().clone(), (clocks.0.clone(), self.operators), signing, nonces.0)
                .booted(Timestamp::UNIX_EPOCH);
        let enrol_door = enrol.clone();
        let api = Api::new(control(), (signatures, enrol), clocks.clone(), self.limits);
        let api = self.keying.reports().into_iter().fold(api, Api::with_reports);
        let api = self.keying.enrolments().into_iter().fold(api, Api::with_enrolments).with_resolver(resolver);
        let hooks = Hooks::new(control(), nonces.1, clocks.clone(), (Forges::default(), Previews::DEFAULT));
        let door = Door::new(self.entering.entry(db.clone()), clocks.clone(), enrol_door, self.entering.config())
            .with_roster(control::Roster::new(db.clone()));
        let door = self.entering.origins().iter().fold(door, |door, origin| door.with_origin(origin.as_str()));
        let passkeys = Webauthn::new(self.entering.relying().clone()).map_err(Unready::invalid("RP_ORIGIN"))?;
        let gates = Ceremonies::new(
            (self.entering.entry(db.clone()), Registry::new(db)),
            clocks.clone(),
            passkeys,
            self.entering.passing(),
        );
        let gates = self.entering.challenges().into_iter().fold(gates, Ceremonies::with_challenges);
        let gates = self.entering.recoveries().into_iter().fold(gates, Ceremonies::with_recoveries);
        Ok(Wired {
            calls: Gate::new(Routed::new(Routed::new(Routed::new(api, hooks), door), gates)),
            control: control(),
            owner,
            clock: clocks.0,
            ready: Cell::new(false),
            limits: self.limits,
            api: self.api,
            said: (Seen::default(), RefCell::new(Vec::new())),
        })
    }
}

/// The routes the API answers: signed calls and webhooks, behind the pending ones.
type Routes<P, N, K, D, R> = Gate<
    Routed<
        Routed<
            Routed<Api<P, Signatures<<P as Ports>::Db, K, Pinned, N>, K, D, R>, Hooks<P, N, K, D>>,
            Door<<P as Ports>::Db, K, D>,
        >,
        Ceremonies<<P as Ports>::Db, K, D, Webauthn>,
    >,
>;

/// The API a Worker answers with: signed calls, the webhooks, and the pending routes in front.
pub struct Wired<P: Ports, N, K, D, R> {
    calls: Routes<P, N, K, D, R>,
    control: Control<P>,
    owner: Id<AccountKind>,
    clock: K,
    ready: Cell<bool>,
    limits: Limits,
    api: String,
    /// What a failure to boot said, and the lines of the log not written yet.
    said: (Seen, RefCell<Vec<String>>),
}

impl<P: Ports, N, K, D, R> fmt::Debug for Wired<P, N, K, D, R> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Wired").field("api", &self.api).field("ready", &self.ready.get()).finish_non_exhaustive()
    }
}

impl<P: Ports + 'static, N, K: Clock, D, R> Wired<P, N, K, D, R> {
    /// The host that answers the API.
    pub fn api(&self) -> &str {
        &self.api
    }

    /// What a body may cost, by route.
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// Makes the operator's account when it is not there. It is asked once for the life of the
    /// isolate, and again by the next request if it failed.
    async fn boot(&self) -> Result<(), control::Error<P>> {
        if self.ready.get() {
            return Ok(());
        }
        let account = NewAccount { id: self.owner, at: self.clock.now() };
        match self.control.add_account(account).await {
            Ok(_) => {}
            Err(error) if matches!(error.refusal(), Some(Refusal::Exists { .. })) => {}
            Err(error) => return Err(error),
        }
        self.ready.set(true);
        Ok(())
    }

    /// The lines of the Worker's log that failures to boot have made since they were last taken:
    /// each failure is one line, with its typed code and the whole chain of causes, and the
    /// answer carries none of it (decision 0371). The Worker's shell writes them.
    pub fn lines(&self) -> Vec<String> {
        std::mem::take(&mut *self.said.1.borrow_mut())
    }

    /// The answer when the control plane could not be made ready: the typed code, its message and
    /// a fix, with `503`; the causes are kept for [`Wired::lines`].
    fn unready(&self, error: &control::Error<P>) -> Reply {
        let unserved = Unserved::new(Kind::Control, error);
        if let Some(line) = self.said.0.line(&unserved) {
            self.said.1.borrow_mut().push(line);
        }
        unserved.reply()
    }
}

impl<P, N, K, D, R> Answers for Wired<P, N, K, D, R>
where
    P: Ports + Clone + 'static,
    P::Db: Db + Clone,
    N: Nonces,
    K: Clock + Clone,
    D: Draw + Clone,
    R: Resolver,
{
    async fn answer(&self, request: &Request) -> Reply {
        match self.boot().await {
            Ok(()) => {
                self.said.0.clear();
                self.calls.answer(request).await
            }
            Err(error) => self.unready(&error),
        }
    }
}
