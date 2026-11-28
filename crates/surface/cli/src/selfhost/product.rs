//! The control plane behind `ink serve --data`: its adapters, its operator, its limits, as one value.
//!
//! The adapters are SQLite in `<data>/ink.db`, a directory of blobs in `<data>/blobs`, the queue
//! in the same database, and a sealing key in `<data>/secret.key`. The one owner is an account
//! with a fixed id. Its credential is a line in `<data>/operator-keys`, a public key that
//! `ink login --data <folder>` adds: the server holds no private key and prints no secret. A
//! `<data>/owner-token` left by an older version is not read, and the start says so.

mod relink;

use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use authority_dns::Chosen;
use authority_repo::Wire;
use blob_dir::Directory;
use build::{Keeping, Runs};
use clock::System;
use control::signin::{Settings, SignIn};
use control::{AccountKind, Control, Domain, Id, NewAccount, Origin, Refusal, Remembered, Treed};
use db::{Applied, Steps};
use db_sqlite::Sqlite;
use edge_api::door::Config;
use edge_api::{
    Api, Ceremonies, Courier, Door, Draws, Enrol, Hooks, Limits, OperatorFile, Outbox, Passing, Rates,
    Remembered as Seen, Routed, Signatures, Signing, Webauthn,
};
use edge_control::{Back, Fronts};
use mail::{Link, LinkBase};
use queue_rows::{Local as Queue, Queued};
use secret_local::Local as Sealer;

pub(crate) use relink::Reissued;

use crate::grammar::args;
use crate::selfhost::dash::{Hosted, Pages};
use crate::selfhost::report::log::Logger;
use crate::selfhost::signin::{Flags, Sender};

/// The adapters of the control plane `ink serve` runs.
pub(crate) type Parts = (Arc<Sqlite>, Directory, Queue<Arc<Sqlite>>, Sealer);

/// The ports of the control plane `ink serve` runs, shared by the API, the lookups of the edge and
/// the loops that run beside them.
pub(crate) type Ports = Arc<Parts>;

/// The half of the edge's lookup that holds a control plane.
pub(crate) type Lookup = Back<Ports, System, Directory>;

/// The database the API and the sign-in share.
pub(crate) type Store = Arc<Sqlite>;

/// Who may call: a signature of the operator's key, or of a key a person approved.
pub(crate) type Callers = Signatures<Store, System, OperatorFile>;

/// The API as `ink serve` wires it, with the sign-in routes beside it.
pub(crate) type Wired = Hosted<
    Routed<
        Routed<
            Routed<Api<Ports, Callers, System, System, Chosen, Wire>, Hooks<Ports, Seen, System, System>>,
            Door<Store, System, System>,
        >,
        Ceremonies<Store, System, System, Webauthn>,
    >,
>;

/// Why the control plane could not be set up.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unready {
    /// A file or folder of the data folder could not be made or read.
    Data {
        /// Where.
        path: PathBuf,
        /// What the system said.
        source: std::io::Error,
    },
    /// An adapter or the migration failed.
    Adapter {
        /// Which part.
        part: &'static str,
        /// Why.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// `--admin-link` found no database in the data folder, so there is no owner to sign in.
    Empty {
        /// Where the database would be.
        path: PathBuf,
    },
    /// A setting is wrong.
    Setting {
        /// Its flag.
        flag: &'static str,
        /// Why.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl std::fmt::Display for Unready {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Data { path, .. } => write!(out, "{} could not be made or read", path.display()),
            Self::Empty { path } => write!(out, "{} does not exist, so there is no owner to sign in", path.display()),
            Self::Adapter { part, .. } => write!(out, "the {part} could not be set up"),
            Self::Setting { flag, .. } => write!(out, "{flag} is not usable"),
        }
    }
}

impl std::error::Error for Unready {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Data { source, .. } => Some(source),
            Self::Empty { .. } => None,
            Self::Adapter { source, .. } | Self::Setting { source, .. } => Some(source.as_ref()),
        }
    }
}

/// What sign-in runs with: the mail sender, and every setting it was given, for the start-up
/// listing.
pub(crate) struct Mailing {
    pub(crate) courier: Courier<Sender, System>,
    pub(crate) told: Logger,
    pub(crate) settings: Settings,
    pub(crate) rates: Rates,
    pub(crate) base: LinkBase,
    pub(crate) outbox: usize,
    pub(crate) secure: bool,
    /// Who passkeys are made for.
    pub(crate) relying: control::passkeys::Relying,
    /// How the client's address is found.
    pub(crate) forwarded: edge_axum::Forwarded,
    /// The first-run link, when this start made it. It is shown once and kept nowhere.
    pub(crate) admin: Option<Link>,
}

/// The control plane, its API, and what was decided on the way.
pub(crate) struct Product {
    pub(crate) api: Wired,
    pub(crate) mailing: Mailing,
    pub(crate) limits: Limits,
    pub(crate) interval: watch::Interval,
    /// The operator's keys file.
    pub(crate) operators: PathBuf,
    /// What the keys and signatures run with.
    pub(crate) keys: crate::command::auth::Resolved,
    /// The ports the loops run over, shared with the API and the lookups.
    pub(crate) ports: Ports,
    /// Where the control plane says its sites are served.
    pub(crate) origin: Origin,
    /// The address a browser reaches this server at, as the start says it.
    pub(crate) site: String,
    /// The data folder.
    pub(crate) data: PathBuf,
    /// How the loops reach an https git remote.
    pub(crate) https: https::Https,
    /// The edge's way to the control plane's sites.
    pub(crate) fronts: Fronts,
    /// The half that answers the edge's lookups.
    pub(crate) back: Option<Lookup>,
    /// The owner token file of an older version, when one is there: it no longer works.
    pub(crate) retired: Option<PathBuf>,
    /// The migrations this start applied to the database, by name.
    pub(crate) migrated: Applied,
    /// What the builds that run in this process have said so far.
    pub(crate) runs: Arc<Runs>,
}

impl Product {
    /// The owner's account: one fixed id, since a self-host has one person.
    const OWNER: [u8; 16] = *b"ink-serve-owner\0";

    fn adapter(part: &'static str) -> impl FnOnce(Box<dyn std::error::Error + Send + Sync>) -> Unready {
        move |source| Unready::Adapter { part, source }
    }

    /// Sets the control plane up in `settings.data`, migrating the database and making the owner.
    #[expect(clippy::too_many_lines, reason = "one sequence of adapters, each a line")]
    pub(crate) fn open(settings: &args::Serve, data: &Path, (site, told): (&str, Logger)) -> Result<Self, Unready> {
        std::fs::create_dir_all(data).map_err(|source| Unready::Data { path: data.to_path_buf(), source })?;
        let file = data.join("ink.db");
        let (db, migrated) = Self::database(&file)?;
        let blobs = Directory::open(data.join("blobs")).map_err(|e| Self::adapter("blob store")(Box::new(e)))?;
        let sealer = Sealer::beside(&file).map_err(|e| Self::adapter("sealing key")(Box::new(e)))?;
        let origin = Self::origin(site)?;
        let ports: Ports = Arc::new((db.clone(), blobs, Queue::new(db.clone()), sealer));
        let control = Control::new(Arc::clone(&ports), origin.clone()).with_policy(settings.hosting.policy());
        let account = Self::owner(&control)?;
        let (operators, retired, keys) = Self::credentials(settings, (data, site))?;
        let limits = Self::limits(settings)?;
        let runs = Arc::new(Runs::new(Self::keeping(settings)?));
        let flags = &settings.signin;
        let secure = Flags::secure(site)?;
        let base = flags.base(site, &settings.api_host)?;
        let (sign, rates) = (flags.settings(), flags.rates());
        let (courier, outbox, capacity) = Self::courier(flags, told.machine())?;
        let db_for_keys = Arc::clone(&db);
        let db_for_roster = Arc::clone(&db);
        let entry = flags.step_up_window.into_iter().fold(SignIn::new(db, sign), SignIn::with_window);
        let relying = flags.relying(site, &settings.api_host)?;
        let passkeys = Webauthn::new(relying.clone())
            .map_err(|e| Unready::Setting { flag: "--rp-origin", source: Box::new(e) })?;
        let gates = Ceremonies::new(
            (entry.clone(), control::passkeys::Registry::new(Arc::clone(&db_for_keys))),
            (System, System),
            passkeys,
            Passing { session: flags.jar(secure)?, ceremony: Flags::ceremony(secure)?, relying: relying.clone() },
        );
        let gates = flags.challenge_limit.into_iter().fold(gates, Ceremonies::with_challenges);
        let gates = flags.recovery_limit.into_iter().fold(gates, Ceremonies::with_recoveries);
        let admin = Self::admin(&entry, account, &base)?;
        let (api, enrol) = Self::api(control, &keys, (account, &operators), (db_for_keys, limits));
        let resolver = settings
            .hosting
            .resolving()
            .map_err(|e| Unready::Setting { flag: "--resolver-timeout", source: Box::new(e) })?;
        let https = Self::https(settings)?;
        let repos = settings
            .forging
            .repos(&https)
            .map_err(|e| Unready::Setting { flag: "--forge-hooks", source: Box::new(e) })?;
        let api = api.with_schemes(settings.hosting.schemes()).with_resolver(resolver.clone()).with_repos(repos);
        let api = api.with_runs(Arc::clone(&runs));
        let api = flags.abuse_limit.into_iter().fold(api, edge_api::Api::with_reports);
        let api = flags.enrol_limit.into_iter().fold(api, edge_api::Api::with_enrolments);
        let (fronts, back) = Self::lookups(&ports, &origin, data, settings)?;
        let config =
            Config { jar: flags.jar(secure)?, base: base.clone(), rates, outbox, reveals: flags.login_get_signs_in };
        let door = flags.allow_origin.iter().fold(
            Door::new(entry, (System, System), enrol, config).with_roster(control::Roster::new(db_for_roster)),
            |door, origin| door.with_origin(origin.as_str()),
        );
        let origins = door.origins().clone();
        let hooks = Hooks::new(
            Control::new(Arc::clone(&ports), origin.clone()).with_policy(settings.hosting.policy()),
            Seen::new(),
            (System, System),
            (settings.forging.limits(), settings.hosting.previews()),
        )
        .enabled(settings.forging.hooks);
        let api = Routed::new(Routed::new(api, hooks), door);
        let policy = settings.hosting.policy();
        let control = Control::new(Arc::clone(&ports), origin.clone()).with_policy(policy);
        let forges = settings
            .forging
            .repos(&https)
            .map_err(|e| Unready::Setting { flag: "--forge-hooks", source: Box::new(e) })?;
        let pages = Pages::new(control, (origins, resolver, forges), (limits, Arc::clone(&runs)));
        let mailing = Mailing {
            courier,
            told,
            settings: sign,
            rates,
            base,
            outbox: capacity,
            secure,
            relying,
            forwarded: flags.forwarded(),
            admin,
        };
        Ok(Self {
            api: Hosted::new(Routed::new(api, gates), pages),
            mailing,
            limits,
            interval: Self::interval(settings)?,
            operators,
            keys,
            ports,
            origin,
            site: site.to_owned(),
            data: data.to_path_buf(),
            https,
            fronts,
            back: Some(back),
            retired,
            migrated,
            runs,
        })
    }

    /// The database at `file`, with every migration applied, and the ones this call applied.
    fn database(file: &Path) -> Result<(Store, Applied), Unready> {
        let db = Arc::new(Sqlite::open(file).map_err(|e| Self::adapter("database")(Box::new(e)))?);
        let steps = Steps::new()
            .with::<Domain>()
            .and_then(Steps::with::<Remembered>)
            .and_then(Steps::with::<Treed>)
            .and_then(Steps::with::<Queued>)
            .and_then(control::Schema::after);
        let steps = steps.map_err(|e| Self::adapter("migration")(Box::new(e)))?;
        let applied = pollster::block_on(steps.apply(&db)).map_err(|e| Self::adapter("migration")(Box::new(e)))?;
        Ok((db, applied))
    }

    /// Where the control plane says its sites are served, from `--origin`.
    fn origin(site: &str) -> Result<Origin, Unready> {
        let url = model::ExternalUrl::parse(site.to_owned())
            .map_err(|e| Unready::Setting { flag: "--origin", source: Box::new(e) })?;
        Origin::try_from(&url).map_err(|e| Unready::Setting { flag: "--origin", source: Box::new(e) })
    }

    /// The mail courier, its outbox and the outbox's capacity.
    fn courier(flags: &Flags, machine: bool) -> Result<(Courier<Sender, System>, Outbox, usize), Unready> {
        let capacity = flags.outbox.unwrap_or(Flags::OUTBOX);
        let outbox = Outbox::new(capacity);
        let rest = flags.courier_rest.unwrap_or(Flags::REST).duration();
        Ok((Courier::new(outbox.clone(), flags.sender(machine)?, System, rest), outbox, capacity))
    }

    /// The edge's lookup over its own control plane and blob directory.
    fn lookups(
        ports: &Ports,
        origin: &Origin,
        data: &Path,
        settings: &args::Serve,
    ) -> Result<(Fronts, Lookup), Unready> {
        let control = Control::new(Arc::clone(ports), origin.clone()).with_policy(settings.hosting.policy());
        let blobs = Directory::open(data.join("blobs")).map_err(|e| Self::adapter("blob store")(Box::new(e)))?;
        Ok(Back::pair(control, System, blobs, settings.hosting.lookup()))
    }

    /// The owner's account, made when it is not there.
    fn owner(control: &Control<Ports>) -> Result<Id<AccountKind>, Unready> {
        let account: Id<AccountKind> = Id::from_bytes(Self::OWNER);
        let added = pollster::block_on(control.add_account(NewAccount { id: account, at: clock::Clock::now(&System) }));
        match added {
            Ok(_) => Ok(account),
            Err(error) if matches!(error.refusal(), Some(Refusal::Exists { .. })) => Ok(account),
            Err(error) => Err(Self::adapter("owner account")(Box::new(error))),
        }
    }

    /// The first-run link, made once: `None` when one was made before or an account can already
    /// sign in. The link is returned here and held nowhere else; the database has its digest.
    fn admin(entry: &SignIn<Store>, account: Id<AccountKind>, base: &LinkBase) -> Result<Option<Link>, Unready> {
        let drawn = Draws(&System).drawn().map_err(|e| Self::adapter("randomness")(Box::new(e)))?;
        let issued = pollster::block_on(entry.admin(Some(account), drawn, clock::Clock::now(&System)))
            .map_err(|e| Self::adapter("first-run link")(Box::new(e)))?;
        Ok(issued.map(|issued| base.link(issued.proof.reveal())))
    }

    /// The operator's keys file, the owner token file of an older version when one is there, and
    /// what signatures run with.
    fn credentials(
        settings: &args::Serve,
        (data, site): (&Path, &str),
    ) -> Result<(PathBuf, Option<PathBuf>, crate::command::auth::Resolved), Unready> {
        let operators = Self::operators(&data.join("operator-keys"))?;
        let old = data.join("owner-token");
        let keys = settings.auth.resolve(&Flags::api_authority(site, &settings.api_host))?;
        Ok((operators, old.exists().then_some(old), keys))
    }

    /// The API over signatures, and the enrolment its door shares.
    fn api(
        control: Control<Ports>,
        keys: &crate::command::auth::Resolved,
        operator: (Id<AccountKind>, &Path),
        parts: (Store, Limits),
    ) -> (Api<Ports, Callers, System, System>, Enrol<Store>) {
        let (account, operators) = operator;
        let (db, limits) = parts;
        let enrol = Enrol::new(db, keys.keys, keys.closing);
        let mut signing = Signing::new(keys.audience.clone(), account);
        signing.window = keys.window;
        signing.nonces = keys.nonces;
        let signatures = Signatures::new(enrol.keys().clone(), (System, OperatorFile::at(operators)), signing);
        (Api::new(control, (signatures, enrol.clone()), (System, System), limits), enrol)
    }

    /// The operator's keys file, made empty when it is not there so its place is known. It holds
    /// public keys only, so a backup of the data folder leaks no credential.
    fn operators(path: &Path) -> Result<PathBuf, Unready> {
        let made = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
        match made {
            Ok(_) => Ok(path.to_path_buf()),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(path.to_path_buf()),
            Err(source) => Err(Unready::Data { path: path.to_path_buf(), source }),
        }
    }

    /// The operator's limits: the flags, over the defaults.
    pub(crate) fn limits(settings: &args::Serve) -> Result<Limits, Unready> {
        let ceiling = Limits::default();
        let asked = edge_api::Asked::default();
        let mut limits = ceiling;
        limits.body = settings.api_body.unwrap_or(ceiling.body);
        limits.archive = settings.upload_bytes.unwrap_or(ceiling.archive);
        limits.files = settings.upload_files.unwrap_or(ceiling.files);
        limits.file = settings.upload_file.unwrap_or(ceiling.file);
        limits.tree = settings.upload_tree.unwrap_or(ceiling.tree);
        limits.part = settings.upload_part.unwrap_or(ceiling.part);
        limits.export = settings.export_bytes.unwrap_or(ceiling.export);
        limits.hook = u64::try_from(settings.forging.limits().body).unwrap_or(ceiling.hook);
        limits.lower(&asked).map_err(|e| Unready::Setting { flag: "the limits", source: Box::new(e) })
    }

    /// What the registry of running builds keeps: the flags, over the defaults.
    pub(crate) fn keeping(settings: &args::Serve) -> Result<Keeping, Unready> {
        let defaults = Keeping::default();
        let count = |flag: &'static str, given: Option<u64>, default: usize| {
            let Some(given) = given else { return Ok(default) };
            let wrong = |source: Box<dyn std::error::Error + Send + Sync>| Unready::Setting { flag, source };
            match usize::try_from(given) {
                Ok(0) => Err(wrong(Box::new(Zero))),
                Ok(count) => Ok(count),
                Err(source) => Err(wrong(Box::new(source))),
            }
        };
        Ok(Keeping {
            builds: count("--live-builds", settings.live_builds, defaults.builds)?,
            events: count("--live-events", settings.live_events, defaults.events)?,
        })
    }

    /// How the loops reach an https git remote: the flags, over the defaults.
    fn https(settings: &args::Serve) -> Result<https::Https, Unready> {
        settings.hosting.https().map_err(|e| Unready::Setting { flag: "--git-ca", source: Box::new(e) })
    }

    /// How often the watch polls: the flags, over the defaults.
    pub(crate) fn interval(settings: &args::Serve) -> Result<watch::Interval, Unready> {
        let defaults = watch::Interval::default();
        let base = settings.poll_interval.map_or(defaults.base(), Duration::from_secs);
        let max = settings.poll_max.map_or(defaults.max(), Duration::from_secs);
        let interval = watch::Interval::new(base, max)
            .map_err(|e| Unready::Setting { flag: "--poll-interval", source: Box::new(e) })?;
        let lookout = settings.hosting.poll_lookout.map_or(defaults.lookout(), Duration::from_secs);
        interval.with_lookout(lookout).map_err(|e| Unready::Setting { flag: "--poll-lookout", source: Box::new(e) })
    }
}

/// A count that must be at least one was zero.
#[derive(Debug)]
struct Zero;

impl std::fmt::Display for Zero {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("the count is at least 1")
    }
}

impl std::error::Error for Zero {}

impl std::fmt::Debug for Product {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Product(..)")
    }
}
