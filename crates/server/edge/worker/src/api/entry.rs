//! What signing in is set by on the Worker (decision 0270): the variables of the door as one typed
//! value, and where its mail goes.

use std::fmt;

use control::passkeys::Relying;
use control::signin::{Expiry, Settings, SignIn, Signup, Ttl};
use db::Db;
use edge_api::door::Config;
use edge_api::{Jar, Name, Outbox, Passing, Rate, Rates};
use mail::{Address, LinkBase};

use crate::api::reading::Reading;
use crate::api::{Unready, Vars};

/// An origin that is plain `http` on a name that is not this machine's: a session cookie that
/// cannot be `Secure` would cross the network in the clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exposed {
    /// The origin as it was given.
    pub origin: String,
}

impl fmt::Display for Exposed {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{} is plain http on a name that is not local: serve it over https", self.origin)
    }
}

impl std::error::Error for Exposed {}

/// A session lifetime that is neither `sliding` nor `absolute`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownExpiry {
    /// What was written, cut short.
    pub written: String,
}

impl fmt::Display for UnknownExpiry {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{:?} is no session lifetime: sliding or absolute", self.written)
    }
}

impl std::error::Error for UnknownExpiry {}

/// Where the mail of the door goes: a relay that takes one JSON message a call and sends it.
#[derive(Clone, Debug)]
pub struct Mailing {
    url: String,
    from: Address,
    token: Option<String>,
}

impl Mailing {
    /// The address the relay is called at.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The sender of every message.
    pub const fn from(&self) -> &Address {
        &self.from
    }

    /// The bearer credential of the relay, when it asks for one.
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// A relay at `url` that sends as `from`, with `token` as its credential.
    pub const fn new(url: String, from: Address, token: Option<String>) -> Self {
        Self { url, from, token }
    }
}

/// The settings of the door: the cookie, the link, the sessions, the limits and the mail.
#[derive(Debug)]
pub struct Entering {
    settings: Settings,
    rates: Rates,
    base: LinkBase,
    jar: Jar,
    outbox: Outbox,
    reveals: bool,
    origins: Vec<String>,
    window: Option<Ttl>,
    mailing: Mailing,
    relying: Relying,
    ceremony: Jar,
    challenges: Option<Rate>,
    recoveries: Option<Rate>,
}

impl Entering {
    /// The most messages that wait for the courier, when `OUTBOX` does not say.
    const OUTBOX: usize = 256;

    /// Reads the variables of the door: `LOGIN_BASE` (where a link points, the API host's `/login`
    /// when it is not set), `LOGIN_TTL`, `SESSION_EXPIRY` (`sliding` or `absolute`), `SESSION_IDLE`,
    /// `SESSION_LIMIT`, `SIGNUP` (`first`, `open` or `closed`; `open` when it is not set, since a
    /// hosted product takes anyone who can read their mail), `RATE_ADDRESS` and `RATE_SOURCE` (as
    /// `5/1h`), `RATE_TRACKED`, `OUTBOX`, `LOGIN_GET` (`true` makes `GET` of a link sign in),
    /// `ALLOW_ORIGIN` (more origins a cookie route takes, comma apart), `STEP_UP` (how recent a
    /// passkey must be), the mail: `MAIL_URL`, `MAIL_FROM` and `MAIL_TOKEN`, and passkeys: `RP_ID`,
    /// `RP_ORIGIN`, `CHALLENGE_LIMIT` and `RECOVERY_LIMIT` (as `5/1h`).
    pub(crate) fn read<V: Vars>(reading: &Reading<'_, V>, site: &str, api: &str) -> Result<Self, Unready> {
        let secure = Self::secure(site)?;
        let scheme = site.split_once("://").map_or("https", |(scheme, _)| scheme);
        let base = match reading.parsed::<LinkBase>("LOGIN_BASE")? {
            Some(base) => base,
            None => format!("{scheme}://{api}/login").parse().map_err(Unready::invalid("LOGIN_BASE"))?,
        };
        let jar = Jar::new(None, "/", secure).map_err(Unready::invalid("ORIGIN"))?;
        let rates = Self::rates(reading)?;
        let capacity = match reading.number("OUTBOX")? {
            Some(capacity) => usize::try_from(capacity).map_err(Unready::invalid("OUTBOX"))?,
            None => Self::OUTBOX,
        };
        let origins = reading
            .optional("ALLOW_ORIGIN")
            .map_or_else(Vec::new, |text| text.split(',').map(|origin| origin.trim().to_owned()).collect());
        let url = reading.text("MAIL_URL")?;
        let url = model::ExternalUrl::parse(url).map_err(Unready::invalid("MAIL_URL"))?.to_string();
        let from = reading.text("MAIL_FROM")?.parse().map_err(Unready::invalid("MAIL_FROM"))?;
        Ok(Self {
            settings: Self::settings(reading)?,
            rates,
            base,
            jar,
            outbox: Outbox::new(capacity),
            reveals: reading.optional("LOGIN_GET").is_some_and(|text| text == "true"),
            origins,
            window: reading.parsed::<Ttl>("STEP_UP")?,
            mailing: Mailing::new(url, from, reading.optional("MAIL_TOKEN")),
            relying: Self::party(reading, scheme, api)?,
            ceremony: Self::ceremony(secure)?,
            challenges: reading.parsed::<Rate>("CHALLENGE_LIMIT")?,
            recoveries: reading.parsed::<Rate>("RECOVERY_LIMIT")?,
        })
    }

    /// Who passkeys are made for: `RP_ID` (the API host without its port when it is not set) and
    /// the origins `RP_ORIGIN` lists, comma apart (the API's own origin when it is not set).
    fn party<V: Vars>(reading: &Reading<'_, V>, scheme: &str, api: &str) -> Result<Relying, Unready> {
        let host = api.rsplit_once(':').map_or(api, |(host, _)| host).to_ascii_lowercase();
        let id = reading.optional("RP_ID").unwrap_or(host);
        let origins = reading.optional("RP_ORIGIN").map_or_else(
            || vec![format!("{scheme}://{api}")],
            |text| text.split(',').map(|origin| origin.trim().to_owned()).collect(),
        );
        let listed: Vec<&str> = origins.iter().map(String::as_str).collect();
        Relying::new(&id, "uses.ink", &listed).map_err(Unready::invalid("RP_ID"))
    }

    /// The ceremony cookie: beside the session cookie, with a name of its own.
    fn ceremony(secure: bool) -> Result<Jar, Unready> {
        let name = if secure { "__Host-ink-ceremony" } else { "ink-ceremony" };
        let name = name.parse::<Name>().map_err(Unready::invalid("ORIGIN"))?;
        Jar::new(Some(name), "/", secure).map_err(Unready::invalid("ORIGIN"))
    }

    /// The limits on asking for links: `RATE_ADDRESS` and `RATE_SOURCE` (as `5/1h`) and `RATE_TRACKED`.
    fn rates<V: Vars>(reading: &Reading<'_, V>) -> Result<Rates, Unready> {
        let mut rates = Rates::default();
        for (name, field) in [("RATE_ADDRESS", &mut rates.address), ("RATE_SOURCE", &mut rates.source)] {
            if let Some(rate) = reading.parsed::<Rate>(name)? {
                *field = rate;
            }
        }
        if let Some(tracked) = reading.number("RATE_TRACKED")? {
            rates.tracked = usize::try_from(tracked).map_err(Unready::invalid("RATE_TRACKED"))?;
        }
        Ok(rates)
    }

    /// The lifetimes of links and sessions, and who may make an account.
    fn settings<V: Vars>(reading: &Reading<'_, V>) -> Result<Settings, Unready> {
        let defaults = Settings::default();
        let limit = reading.parsed::<Ttl>("SESSION_LIMIT")?.unwrap_or(Settings::LIMIT);
        let idle = reading.parsed::<Ttl>("SESSION_IDLE")?.unwrap_or(Settings::IDLE).min(limit);
        let session = match reading.optional("SESSION_EXPIRY").as_deref() {
            None | Some("sliding") => Expiry::Sliding { idle, limit },
            Some("absolute") => Expiry::Absolute { ttl: limit },
            Some(other) => {
                let written = other.chars().take(40).collect();
                return Err(Unready::invalid("SESSION_EXPIRY")(UnknownExpiry { written }));
            }
        };
        Ok(Settings {
            login: reading.parsed::<Ttl>("LOGIN_TTL")?.unwrap_or(defaults.login),
            admin: defaults.admin,
            session,
            signup: reading.parsed::<Signup>("SIGNUP")?.unwrap_or(Signup::Open),
        })
    }

    /// Whether the cookie is `Secure`: it is on `https`, and `http` is taken for a name that is
    /// this machine's only.
    fn secure(origin: &str) -> Result<bool, Unready> {
        if origin.starts_with("https://") {
            return Ok(true);
        }
        let host = origin.trim_start_matches("http://").split(['/', ':']).next().unwrap_or_default();
        let local = host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1" || host == "[::1]";
        if local { Ok(false) } else { Err(Unready::invalid("ORIGIN")(Exposed { origin: origin.to_owned() })) }
    }

    /// The sign-in store over `db`, with the step-up window when one is set.
    pub fn entry<D: Db>(&self, db: D) -> SignIn<D> {
        self.window.into_iter().fold(SignIn::new(db, self.settings), SignIn::with_window)
    }

    /// The door's configuration, sharing the outbox with the courier.
    pub fn config(&self) -> Config {
        Config {
            jar: self.jar.clone(),
            base: self.base.clone(),
            rates: self.rates,
            outbox: self.outbox.clone(),
            reveals: self.reveals,
        }
    }

    /// How the passkey routes are set up: the cookies and who passkeys are made for.
    pub fn passing(&self) -> Passing {
        Passing { session: self.jar.clone(), ceremony: self.ceremony.clone(), relying: self.relying.clone() }
    }

    /// Who passkeys are made for.
    pub const fn relying(&self) -> &Relying {
        &self.relying
    }

    /// The rate of starting a passkey sign-in, per source, when one is set.
    pub const fn challenges(&self) -> Option<Rate> {
        self.challenges
    }

    /// The rate of spending recovery codes, per source, when one is set.
    pub const fn recoveries(&self) -> Option<Rate> {
        self.recoveries
    }

    /// The origins a cookie route takes a state-changing request from, besides the link's.
    pub fn origins(&self) -> &[String] {
        &self.origins
    }

    /// The outbox the door fills and the courier empties.
    pub const fn outbox(&self) -> &Outbox {
        &self.outbox
    }

    /// Where the mail goes.
    pub const fn mailing(&self) -> &Mailing {
        &self.mailing
    }
}
