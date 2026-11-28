//! The sign-in use cases, over the row port alone.

use db::{Constraint, Db, Statement};
use jiff::Timestamp;
use mail::Address;
use sea_query::{Expr, ExprTrait, IntoTableRef, Order, Query};

use super::{
    Audit, Context, Digest, Drawn, Entered, Error, Factor, Issued, Label, Passed, Pending, Presented, Proof, Purpose,
    Refused, Relinked, Requested, Session, Settings, Sort, Ttl,
};
use control_rows::fields::Fields;
use control_rows::id::{Account as AccountKind, Id, Session as SessionKind};
use control_rows::table;

/// Signing in over a database: one-time links, sessions, the first-run link and the policy
/// that says who may make an account.
///
/// It needs only the row port, so a credential check can hold one without the rest of the
/// control plane. The caller draws every secret and id ([`Drawn`]) and says what time it is, so
/// no call reads a clock or random numbers.
///
/// A link is used by one `UPDATE ... WHERE used_at IS NULL`: of two calls that present the same
/// link, the database lets one change the row and the other changes nothing and is refused. If
/// the rows of the sign-in itself then fail to write, the link is spent and the person asks for
/// another.
#[derive(Clone, Debug)]
pub struct SignIn<D> {
    db: D,
    settings: Settings,
    step_up: Ttl,
}

/// A one-time token to store.
struct Draft<'a> {
    context: Context,
    purpose: Purpose,
    address: Option<&'a Address>,
    account: Option<Id<AccountKind>>,
    slot: Option<&'static str>,
    proof: Proof,
    expires: Timestamp,
}

/// What a sign-in writes besides its session.
struct Making {
    session: Session,
    digest: Digest,
    account: Id<AccountKind>,
    fresh: bool,
    attach: Option<Address>,
    factor: Id<control_rows::id::Factor>,
    now: Timestamp,
}

/// What a stored link says.
struct Link {
    purpose: Purpose,
    address: Option<Address>,
    account: Option<Id<AccountKind>>,
}

impl<D: Db> SignIn<D> {
    /// The slot the first-run link takes, which only one row can.
    const SLOT: &'static str = "admin";

    /// How long after a passkey sign-in a session may add or remove a credential: five minutes.
    pub const STEP_UP: Ttl = Ttl::secs(300);

    /// Sign-in on `db`, under `settings`.
    pub const fn new(db: D, settings: Settings) -> Self {
        Self { db, settings, step_up: Self::STEP_UP }
    }

    /// The same sign-in with another step-up window: how recent a passkey sign-in must be for a
    /// session to add or remove a credential or approve a key.
    #[must_use]
    pub const fn with_window(mut self, window: Ttl) -> Self {
        self.step_up = window;
        self
    }

    /// The step-up window.
    pub const fn step_up(&self) -> Ttl {
        self.step_up
    }

    /// The settings it runs under.
    pub const fn settings(&self) -> &Settings {
        &self.settings
    }

    async fn found(&self, table: impl IntoTableRef, filter: Expr) -> Result<bool, Error<D::Error>> {
        let select = Query::select().expr(Expr::val(1_i64)).from(table).and_where(filter).limit(1).to_owned();
        Ok(self.db.first(select.into()).await?.is_some())
    }

    /// Whether `session` may add or remove a credential now (`docs/auth.md` section 8, step-up).
    /// It may when its account has no passkey yet, because there is nothing to prove it with and the
    /// session is as strong as the link that made it, or when a passkey made the session within the
    /// step-up window. A session made by an email link is no step-up once a passkey exists: the
    /// person signs in with the passkey again, which makes a fresh session.
    pub async fn stepped(&self, session: &Session, now: Timestamp) -> Result<bool, Error<D::Error>> {
        let mine = Expr::col(table::Passkey::AccountId).eq(session.account.to_string());
        if !self.found(table::Passkey::Table, mine).await? {
            return Ok(true);
        }
        if self.step_up.after(session.created)? <= now {
            return Ok(false);
        }
        self.found(table::PasskeySession::Table, Expr::col(table::PasskeySession::SessionId).eq(session.id.to_string()))
            .await
    }

    /// The account that holds a link credential at `address`.
    async fn holder(&self, address: &Address) -> Result<Option<Id<AccountKind>>, Error<D::Error>> {
        let select = Query::select()
            .column(table::Factor::AccountId)
            .from(table::Factor::Table)
            .and_where(Expr::col(table::Factor::Kind).eq(Sort::Link.name()))
            .and_where(Expr::col(table::Factor::Address).eq(address.as_str()))
            .to_owned();
        let row = self.db.first(select.into()).await?;
        Ok(row.map(|row| Fields(&row).id(table::Factor::AccountId)).transpose()?)
    }

    /// Whether the sign-up policy lets an address with no account make one.
    async fn allowed(&self) -> Result<bool, Error<D::Error>> {
        match self.settings.signup {
            super::Signup::Open => Ok(true),
            super::Signup::Closed => Ok(false),
            // the first account: nobody has an account to sign in to and no first-run link was made
            super::Signup::First => {
                let taken = self.found(table::Factor::Table, Expr::col(table::Factor::Id).is_not_null()).await?;
                let issued =
                    self.found(table::Challenge::Table, Expr::col(table::Challenge::Slot).eq(Self::SLOT)).await?;
                Ok(!(taken || issued))
            }
        }
    }

    async fn issue(&self, draft: Draft<'_>, now: Timestamp) -> Result<Issued, Error<D::Error>> {
        let digest = draft.context.digest(&draft.proof);
        let insert = Query::insert()
            .into_table(table::Challenge::Table)
            .columns([
                table::Challenge::Digest,
                table::Challenge::Purpose,
                table::Challenge::Address,
                table::Challenge::AccountId,
                table::Challenge::Slot,
                table::Challenge::CreatedAt,
                table::Challenge::ExpiresAt,
            ])
            .values([
                Expr::val(digest.as_bytes().as_slice()),
                Expr::val(draft.purpose.name()),
                Expr::val(draft.address.map(|address| address.as_str().to_owned())),
                Expr::val(draft.account.map(|account| account.to_string())),
                Expr::val(draft.slot),
                Expr::val(now.as_millisecond()),
                Expr::val(draft.expires.as_millisecond()),
            ])?
            .to_owned();
        self.db.run(insert.into()).await?;
        Ok(Issued { proof: draft.proof, expires: draft.expires, address: draft.address.cloned() })
    }

    /// Makes a sign-in link for `address`, when there is an account at it or the sign-up policy
    /// would make one. A link for an address with no account makes the account when it is used.
    /// Expired rows are swept on the way.
    pub async fn request(&self, address: &Address, drawn: Drawn, now: Timestamp) -> Result<Requested, Error<D::Error>> {
        let account = self.holder(address).await?;
        let wanted = account.is_some() || self.allowed().await?;
        self.purge(now).await?;
        if !wanted {
            return Ok(Requested::Declined);
        }
        let draft = Draft {
            context: Context::Challenge,
            purpose: Purpose::Login,
            address: Some(address),
            account,
            slot: None,
            proof: drawn.proof,
            expires: self.settings.login.after(now)?,
        };
        Ok(Requested::Issued(self.issue(draft, now).await?))
    }

    /// Makes the first-run link, which signs in `account` (or makes an account when there is
    /// none given) when it is used. It is made once: `None` says one was made before, whether or
    /// not it was used, or that an account already has a way to sign in. The secret is returned
    /// here and nowhere else; the row holds its digest.
    pub async fn admin(
        &self,
        account: Option<Id<AccountKind>>,
        drawn: Drawn,
        now: Timestamp,
    ) -> Result<Option<Issued>, Error<D::Error>> {
        if self.found(table::Factor::Table, Expr::col(table::Factor::Id).is_not_null()).await? {
            return Ok(None);
        }
        let draft = Draft {
            context: Context::Challenge,
            purpose: Purpose::Admin,
            address: None,
            account,
            slot: Some(Self::SLOT),
            proof: drawn.proof,
            expires: self.settings.admin.after(now)?,
        };
        match self.issue(draft, now).await {
            Ok(issued) => Ok(Some(issued)),
            Err(Error::Db(error)) if error.constraint() == Some(Constraint::Unique) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Makes a fresh link for `account` when its first-run link is lost (decision 0301). An
    /// account that has a link address gets a sign-in link for it, which works once like any other.
    /// An account that never used its first-run link gets a new one in its place: the old one is
    /// deleted, so only the newest works. No session is looked at, because holding the data folder
    /// is what this proves.
    pub async fn relink(
        &self,
        account: Id<AccountKind>,
        drawn: Drawn,
        now: Timestamp,
    ) -> Result<Relinked, Error<D::Error>> {
        let mine = Query::select()
            .column(table::Factor::Address)
            .from(table::Factor::Table)
            .and_where(Expr::col(table::Factor::Kind).eq(Sort::Link.name()))
            .and_where(Expr::col(table::Factor::AccountId).eq(account.to_string()))
            .limit(1)
            .to_owned();
        let address = self.db.first(mine.into()).await?;
        let address = address.map(|row| Fields(&row).address(table::Factor::Address)).transpose()?;
        let (purpose, slot, expires) = match &address {
            Some(_) => (Purpose::Login, None, self.settings.login.after(now)?),
            None => (Purpose::Admin, Some(Self::SLOT), self.settings.admin.after(now)?),
        };
        if slot.is_some() {
            let old = Query::delete()
                .from_table(table::Challenge::Table)
                .and_where(Expr::col(table::Challenge::Slot).eq(Self::SLOT))
                .to_owned();
            self.db.run(old.into()).await?;
        }
        let draft = Draft {
            context: Context::Challenge,
            purpose,
            address: address.as_ref(),
            account: Some(account),
            slot,
            proof: drawn.proof,
            expires,
        };
        let issued = self.issue(draft, now).await?;
        Ok(if address.is_some() { Relinked::Login(issued) } else { Relinked::Admin(issued) })
    }

    /// The link a digest names, if it has not been used or ended. The stored digest is compared
    /// with the presented one in constant time, though the lookup already named it.
    async fn live(&self, digest: &Digest, now: Timestamp) -> Result<Option<(Link, Pending)>, Error<D::Error>> {
        let select = Query::select()
            .columns([
                table::Challenge::Digest,
                table::Challenge::Purpose,
                table::Challenge::Address,
                table::Challenge::AccountId,
                table::Challenge::ExpiresAt,
            ])
            .from(table::Challenge::Table)
            .and_where(Expr::col(table::Challenge::Digest).eq(digest.as_bytes().as_slice()))
            .and_where(Expr::col(table::Challenge::UsedAt).is_null())
            .and_where(Expr::col(table::Challenge::ExpiresAt).gt(now.as_millisecond()))
            .to_owned();
        let Some(row) = self.db.first(select.into()).await? else { return Ok(None) };
        let fields = Fields(&row);
        if fields.digest(table::Challenge::Digest)? != *digest {
            return Ok(None);
        }
        let purpose = fields.name(table::Challenge::Purpose, &Purpose::NAMES)?;
        let expires = fields.time(table::Challenge::ExpiresAt)?;
        let link = Link {
            purpose,
            address: fields.maybe_address(table::Challenge::Address)?,
            account: fields.maybe_id(table::Challenge::AccountId)?,
        };
        Ok(Some((link, Pending { purpose, expires })))
    }

    /// What a link is for and when it stops working, without using it. `None` for a link that
    /// was never made, was used, or ended, which look the same.
    pub async fn peek(&self, proof: &Proof, now: Timestamp) -> Result<Option<Pending>, Error<D::Error>> {
        Ok(self.live(&Context::Challenge.digest(proof), now).await?.map(|(_, pending)| pending))
    }

    /// Makes a one-time proof that someone can read mail at `address` (`ink:authority-email`,
    /// decision 0094). It is stored like a sign-in link, in the `challenge` table, under its own
    /// digest key ([`Context::Authority`]), so it is no sign-in and a sign-in link is no proof of
    /// an address. The row's purpose says `login` because the table's check allows no other; the
    /// digest key is what tells them apart. It lives for `ttl` and no account is needed.
    pub async fn vouch(
        &self,
        address: &Address,
        proof: Proof,
        (ttl, now): (Ttl, Timestamp),
    ) -> Result<Issued, Error<D::Error>> {
        self.purge(now).await?;
        let draft = Draft {
            context: Context::Authority,
            purpose: Purpose::Login,
            address: Some(address),
            account: None,
            slot: None,
            proof,
            expires: ttl.after(now)?,
        };
        self.issue(draft, now).await
    }

    /// Spends a proof made by [`SignIn::vouch`] and returns the address it was mailed to. No
    /// session is made and no account is touched. A proof that was never made, was used, ended,
    /// or is a sign-in link is [`Refused::Unusable`], and the answer does not say which.
    pub async fn attest(&self, proof: &Proof, now: Timestamp) -> Result<Address, Error<D::Error>> {
        let digest = Context::Authority.digest(proof);
        let (link, _) = self.live(&digest, now).await?.ok_or(Refused::Unusable)?;
        let address = link.address.ok_or(Refused::Unusable)?;
        let spend = Query::update()
            .table(table::Challenge::Table)
            .value(table::Challenge::UsedAt, now.as_millisecond())
            .and_where(Expr::col(table::Challenge::Digest).eq(digest.as_bytes().as_slice()))
            .and_where(Expr::col(table::Challenge::UsedAt).is_null())
            .and_where(Expr::col(table::Challenge::ExpiresAt).gt(now.as_millisecond()))
            .to_owned();
        if self.db.run(spend.into()).await?.changes != 1 {
            return Err(Refused::Unusable.into());
        }
        Ok(address)
    }

    /// Uses a link and signs in. For the first-run link, `address` is the one to give the
    /// owner's account so it can sign in by mail later; for other links it is ignored.
    ///
    /// Everything that can be checked is checked before the link is spent. The link is spent
    /// by a conditional update that only one caller wins.
    pub async fn redeem(
        &self,
        presented: Presented<'_>,
        drawn: Drawn,
        now: Timestamp,
    ) -> Result<Entered, Error<D::Error>> {
        let Presented { proof, address } = presented;
        let digest = Context::Challenge.digest(proof);
        let (link, _) = self.live(&digest, now).await?.ok_or(Refused::Unusable)?;
        let (attach, fresh) = self.target(&link, address).await?;
        let account = link.account.unwrap_or(drawn.account);
        let spend = Query::update()
            .table(table::Challenge::Table)
            .value(table::Challenge::UsedAt, now.as_millisecond())
            .and_where(Expr::col(table::Challenge::Digest).eq(digest.as_bytes().as_slice()))
            .and_where(Expr::col(table::Challenge::UsedAt).is_null())
            .and_where(Expr::col(table::Challenge::ExpiresAt).gt(now.as_millisecond()))
            .to_owned();
        if self.db.run(spend.into()).await?.changes != 1 {
            return Err(Refused::Unusable.into());
        }
        let ends = self.settings.session.begin(now)?;
        let session =
            Session { id: drawn.session, account, created: now, seen: now, expires: ends.expires, limit: ends.limit };
        let digest = Context::Session.digest(&drawn.proof);
        let making = Making { session, digest, account, fresh, attach, factor: drawn.factor, now };
        self.db.batch(Self::statements(&making)?).await?;
        Ok(Entered { session, secret: drawn.proof, account, created: fresh })
    }

    /// Signs in the account a passkey just proved, with a session of its own. The session is
    /// linked to the passkey, so removing the passkey ends it, and the sign-in is an event.
    /// Everything else about the session is the same as a link's: a 256-bit secret of which only
    /// the digest is stored, an absolute limit and an idle limit.
    pub async fn enter(&self, passed: Passed, drawn: Drawn, now: Timestamp) -> Result<Entered, Error<D::Error>> {
        let Passed { account, passkey } = passed;
        let ends = self.settings.session.begin(now)?;
        let session =
            Session { id: drawn.session, account, created: now, seen: now, expires: ends.expires, limit: ends.limit };
        let digest = Context::Session.digest(&drawn.proof);
        let link = Query::insert()
            .into_table(table::PasskeySession::Table)
            .columns([table::PasskeySession::SessionId, table::PasskeySession::PasskeyId])
            .values([Expr::val(session.id.to_string()), Expr::val(passkey.to_string())])?
            .to_owned();
        let audit = Audit::SignedIn { passkey }.statement(account, now)?;
        self.db.batch(vec![Self::row(&session, &digest)?, link.into(), audit]).await?;
        Ok(Entered { session, secret: drawn.proof, account, created: false })
    }

    /// Who a link signs in as: the address to give a new account, and whether the account is new.
    /// Every refusal that can be known before the link is spent is made here.
    async fn target(&self, link: &Link, address: Option<&Address>) -> Result<(Option<Address>, bool), Error<D::Error>> {
        let fresh = link.account.is_none();
        match link.purpose {
            Purpose::Login => {
                if fresh && !self.allowed().await? {
                    return Err(Refused::Closed.into());
                }
                Ok((link.address.clone().filter(|_| fresh), fresh))
            }
            Purpose::Admin => {
                if let Some(wanted) = address
                    && self.holder(wanted).await?.is_some()
                {
                    return Err(Refused::Taken { address: wanted.clone() }.into());
                }
                Ok((address.cloned(), fresh))
            }
        }
    }

    /// The rows of a sign-in, in the order they are written: the account, its way to sign in, the session.
    fn statements(making: &Making) -> Result<Vec<Statement>, Error<D::Error>> {
        let (account, now) = (making.account, making.now);
        let mut rows: Vec<Statement> = Vec::new();
        if making.fresh {
            rows.push(
                Query::insert()
                    .into_table(table::Account::Table)
                    .columns([table::Account::Id, table::Account::CreatedAt])
                    .values([Expr::val(account.to_string()), Expr::val(now.as_millisecond())])?
                    .to_owned()
                    .into(),
            );
        }
        if let Some(address) = &making.attach {
            rows.push(
                Query::insert()
                    .into_table(table::Factor::Table)
                    .columns([
                        table::Factor::Id,
                        table::Factor::AccountId,
                        table::Factor::Kind,
                        table::Factor::Address,
                        table::Factor::CreatedAt,
                    ])
                    .values([
                        Expr::val(making.factor.to_string()),
                        Expr::val(account.to_string()),
                        Expr::val(Sort::Link.name()),
                        Expr::val(address.as_str().to_owned()),
                        Expr::val(now.as_millisecond()),
                    ])?
                    .to_owned()
                    .into(),
            );
        }
        rows.push(Self::row(&making.session, &making.digest)?);
        Ok(rows)
    }

    fn row(session: &Session, digest: &Digest) -> Result<Statement, Error<D::Error>> {
        Ok(Query::insert()
            .into_table(table::Session::Table)
            .columns([
                table::Session::Id,
                table::Session::Digest,
                table::Session::AccountId,
                table::Session::CreatedAt,
                table::Session::SeenAt,
                table::Session::ExpiresAt,
                table::Session::LimitAt,
            ])
            .values([
                Expr::val(session.id.to_string()),
                Expr::val(digest.as_bytes().as_slice()),
                Expr::val(session.account.to_string()),
                Expr::val(session.created.as_millisecond()),
                Expr::val(session.seen.as_millisecond()),
                Expr::val(session.expires.as_millisecond()),
                Expr::val(session.limit.as_millisecond()),
            ])?
            .to_owned()
            .into())
    }

    /// The session a secret belongs to, if it was not revoked and has not ended. A sliding
    /// session is moved on by the use, as far as its limit.
    pub async fn resolve(&self, proof: &Proof, now: Timestamp) -> Result<Option<Session>, Error<D::Error>> {
        let digest = Context::Session.digest(proof);
        let select = Query::select()
            .columns(Session::COLUMNS)
            .from(table::Session::Table)
            .and_where(Expr::col(table::Session::Digest).eq(digest.as_bytes().as_slice()))
            .and_where(Expr::col(table::Session::RevokedAt).is_null())
            .and_where(Expr::col(table::Session::ExpiresAt).gt(now.as_millisecond()))
            .to_owned();
        let Some(row) = self.db.first(select.into()).await? else { return Ok(None) };
        if Fields(&row).digest(table::Session::Digest)? != digest {
            return Ok(None);
        }
        let mut session = Session::try_from(&row)?;
        if let Some(next) = self.settings.session.slide(now, session.ends())? {
            let touch = Query::update()
                .table(table::Session::Table)
                .value(table::Session::ExpiresAt, next.as_millisecond())
                .value(table::Session::SeenAt, now.as_millisecond())
                .and_where(Expr::col(table::Session::Id).eq(session.id.to_string()))
                .and_where(Expr::col(table::Session::RevokedAt).is_null())
                .to_owned();
            self.db.run(touch.into()).await?;
            session.expires = next;
            session.seen = now;
        }
        Ok(Some(session))
    }

    async fn revoked(&self, filter: Expr, now: Timestamp) -> Result<u64, Error<D::Error>> {
        let revoke = Query::update()
            .table(table::Session::Table)
            .value(table::Session::RevokedAt, now.as_millisecond())
            .and_where(Expr::col(table::Session::RevokedAt).is_null())
            .and_where(Expr::col(table::Session::ExpiresAt).gt(now.as_millisecond()))
            .and_where(filter)
            .to_owned();
        Ok(self.db.run(revoke.into()).await?.changes)
    }

    /// Ends the session a secret belongs to. Whether there was one to end.
    pub async fn end(&self, proof: &Proof, now: Timestamp) -> Result<bool, Error<D::Error>> {
        let digest = Context::Session.digest(proof);
        let filter = Expr::col(table::Session::Digest).eq(digest.as_bytes().as_slice());
        Ok(self.revoked(filter, now).await? == 1)
    }

    /// Ends one of an account's sessions, by its id. Another account's session is not found.
    pub async fn revoke(
        &self,
        account: Id<AccountKind>,
        id: Id<SessionKind>,
        now: Timestamp,
    ) -> Result<bool, Error<D::Error>> {
        let filter = Expr::col(table::Session::Id)
            .eq(id.to_string())
            .and(Expr::col(table::Session::AccountId).eq(account.to_string()));
        Ok(self.revoked(filter, now).await? == 1)
    }

    /// Ends every session of an account. How many there were.
    pub async fn revoke_all(&self, account: Id<AccountKind>, now: Timestamp) -> Result<u64, Error<D::Error>> {
        self.revoked(Expr::col(table::Session::AccountId).eq(account.to_string()), now).await
    }

    /// An account's sessions that are still good, newest first.
    pub async fn sessions(&self, account: Id<AccountKind>, now: Timestamp) -> Result<Vec<Session>, Error<D::Error>> {
        let select = Query::select()
            .columns(Session::COLUMNS)
            .from(table::Session::Table)
            .and_where(Expr::col(table::Session::AccountId).eq(account.to_string()))
            .and_where(Expr::col(table::Session::RevokedAt).is_null())
            .and_where(Expr::col(table::Session::ExpiresAt).gt(now.as_millisecond()))
            .order_by(table::Session::CreatedAt, Order::Desc)
            .order_by(table::Session::Id, Order::Asc)
            .to_owned();
        let rows = self.db.rows(select.into()).await?;
        Ok(rows.iter().map(Session::try_from).collect::<Result<_, _>>()?)
    }

    /// Names one of an account's live sessions, or takes its name away with `None`. `false` when
    /// the account has no live session with that id.
    pub async fn name(
        &self,
        account: Id<AccountKind>,
        (id, label): (Id<SessionKind>, Option<&Label>),
        now: Timestamp,
    ) -> Result<bool, Error<D::Error>> {
        let mine = self.sessions(account, now).await?;
        if !mine.iter().any(|session| session.id == id) {
            return Ok(false);
        }
        let clear = Query::delete()
            .from_table(table::SessionLabel::Table)
            .and_where(Expr::col(table::SessionLabel::SessionId).eq(id.to_string()))
            .to_owned();
        let mut steps = vec![clear.into()];
        if let Some(label) = label {
            let insert = Query::insert()
                .into_table(table::SessionLabel::Table)
                .columns([table::SessionLabel::SessionId, table::SessionLabel::Label])
                .values([Expr::val(id.to_string()), Expr::val(label.as_str())])?
                .to_owned();
            steps.push(insert.into());
        }
        self.db.batch(steps).await?;
        Ok(true)
    }

    /// The names of an account's sessions, by session id. A session with no name has no entry.
    pub async fn names(&self, account: Id<AccountKind>) -> Result<Vec<(Id<SessionKind>, String)>, Error<D::Error>> {
        let select = Query::select()
            .columns([
                (table::SessionLabel::Table, table::SessionLabel::SessionId),
                (table::SessionLabel::Table, table::SessionLabel::Label),
            ])
            .from(table::SessionLabel::Table)
            .inner_join(
                table::Session::Table,
                Expr::col((table::SessionLabel::Table, table::SessionLabel::SessionId))
                    .equals((table::Session::Table, table::Session::Id)),
            )
            .and_where(Expr::col((table::Session::Table, table::Session::AccountId)).eq(account.to_string()))
            .to_owned();
        let rows = self.db.rows(select.into()).await?;
        let mut named = Vec::new();
        for row in &rows {
            let fields = Fields(row);
            named.push((fields.id(table::SessionLabel::SessionId)?, fields.text(table::SessionLabel::Label)?));
        }
        Ok(named)
    }

    /// What an account can sign in with.
    pub async fn factors(&self, account: Id<AccountKind>) -> Result<Vec<Factor>, Error<D::Error>> {
        let select = Query::select()
            .columns([
                table::Factor::Id,
                table::Factor::AccountId,
                table::Factor::Kind,
                table::Factor::Address,
                table::Factor::CreatedAt,
            ])
            .from(table::Factor::Table)
            .and_where(Expr::col(table::Factor::AccountId).eq(account.to_string()))
            .order_by(table::Factor::CreatedAt, Order::Asc)
            .order_by(table::Factor::Id, Order::Asc)
            .to_owned();
        let rows = self.db.rows(select.into()).await?;
        Ok(rows.iter().map(Factor::try_from).collect::<Result<_, _>>()?)
    }

    /// Deletes links and sessions that have ended. The first-run link's row stays, so it cannot
    /// be made again.
    pub async fn purge(&self, now: Timestamp) -> Result<(), Error<D::Error>> {
        let links = Query::delete()
            .from_table(table::Challenge::Table)
            .and_where(Expr::col(table::Challenge::ExpiresAt).lt(now.as_millisecond()))
            .and_where(Expr::col(table::Challenge::Slot).is_null())
            .to_owned();
        let ended = Query::select()
            .column(table::Session::Id)
            .from(table::Session::Table)
            .and_where(Expr::col(table::Session::ExpiresAt).lt(now.as_millisecond()))
            .to_owned();
        let names = Query::delete()
            .from_table(table::SessionLabel::Table)
            .and_where(Expr::col(table::SessionLabel::SessionId).in_subquery(ended))
            .to_owned();
        let sessions = Query::delete()
            .from_table(table::Session::Table)
            .and_where(Expr::col(table::Session::ExpiresAt).lt(now.as_millisecond()))
            .to_owned();
        self.db.batch(vec![links.into(), names.into(), sessions.into()]).await?;
        Ok(())
    }
}
