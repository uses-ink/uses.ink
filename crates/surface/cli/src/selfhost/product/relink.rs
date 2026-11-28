//! `ink serve --admin-link`: a fresh sign-in link for the operator when the first-run link is
//! lost (decision 0301). It opens the data folder's database, makes the link, prints it and
//! leaves; nothing is bound, and a running server is not asked.

use std::path::Path;

use clock::System;
use control::signin::{Relinked, SignIn};
use mail::Link;

use super::{Product, Unready};
use crate::grammar::args;
use crate::selfhost::report::startup::Span;

/// The link made and how long it works.
#[derive(Debug)]
pub(crate) struct Reissued {
    /// The link. A secret: opening it signs in as the owner.
    pub(crate) link: Link,
    /// How long it works.
    pub(crate) valid: Span,
    /// Whether it is the first-run link again, as opposed to a sign-in link for the owner's
    /// address.
    pub(crate) first: bool,
}

impl Product {
    /// Makes the owner a fresh link in `data`, which must already hold a database. Sessions that
    /// exist are no reason to refuse: whoever can read the data folder can sign in as its owner
    /// by other means, so the refusal would only make a lost link permanent.
    pub(crate) fn relink(settings: &args::Serve, data: &Path, site: &str) -> Result<Reissued, Unready> {
        let file = data.join("ink.db");
        if !file.is_file() {
            return Err(Unready::Empty { path: file });
        }
        let (db, _) = Self::database(&file)?;
        let flags = &settings.signin;
        let base = flags.base(site, &settings.api_host)?;
        let sign = flags.settings();
        let (admin, login) = (sign.admin, sign.login);
        let entry = SignIn::new(db, sign);
        let drawn = edge_api::Draws(&System).drawn().map_err(|e| Self::adapter("randomness")(Box::new(e)))?;
        let account = control::Id::from_bytes(Self::OWNER);
        let made = pollster::block_on(entry.relink(account, drawn, clock::Clock::now(&System)))
            .map_err(|e| Self::adapter("first-run link")(Box::new(e)))?;
        let (first, valid) = match &made {
            Relinked::Admin(_) => (true, admin),
            _ => (false, login),
        };
        let link = base.link(made.issued().proof.reveal());
        Ok(Reissued { link, valid: Span(valid.duration()), first })
    }
}
