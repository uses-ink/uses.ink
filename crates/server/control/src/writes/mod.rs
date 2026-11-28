//! What builds wrote through the blob gateway, as rows (decision 0373): the ledger the gateway's
//! caps are counted from, and the queue of pending blobs the collector of 0150 empties.

mod migration;

use std::fmt;

use build::{Allowance, BuildId, Reserving, Tally, Writes};
use db::Db;
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query, SelectStatement, SubQueryStatement};

use crate::id::{Id, IdError, Site};
use crate::table::{self, Computed};
use crate::{Control, Error, Ports};

pub use migration::Counted;

/// Why the write ledger failed.
#[non_exhaustive]
pub enum Unwritable<P: Ports> {
    /// The tenant is not a site's id, so no row can name it.
    Tenant(IdError),
    /// The control plane failed.
    Control(Error<P>),
}

impl<P: Ports> fmt::Debug for Unwritable<P> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tenant(error) => out.debug_tuple("Tenant").field(error).finish(),
            Self::Control(error) => out.debug_tuple("Control").field(error).finish(),
        }
    }
}

impl<P: Ports> fmt::Display for Unwritable<P> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tenant(_) => out.write_str("the tenant of a gateway write is not a site's id"),
            Self::Control(_) => out.write_str("the control plane failed the write ledger"),
        }
    }
}

impl<P: Ports + 'static> std::error::Error for Unwritable<P> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Tenant(source) => Some(source),
            Self::Control(source) => Some(source),
        }
    }
}

impl<P: Ports> From<Error<P>> for Unwritable<P> {
    fn from(error: Error<P>) -> Self {
        Self::Control(error)
    }
}

impl<P: Ports> Control<P> {
    /// The site a tenant is: a site's blobs are keyed by its id.
    fn site_of(tenant: &blob::Tenant) -> Result<Id<Site>, Unwritable<P>> {
        tenant.as_str().parse().map_err(Unwritable::Tenant)
    }

    /// The bytes written where `column` is `key`, and, for a tenant, since `since`.
    fn written(column: table::Gateway, key: &str, since: Option<i64>) -> SelectStatement {
        let mut sum = Query::select()
            .expr_as(
                Func::coalesce([Func::sum(Expr::col(table::Gateway::Bytes)).into(), Expr::val(0_i64)]),
                Computed::Count,
            )
            .from(table::Gateway::Table)
            .and_where(Expr::col(column).eq(key))
            .to_owned();
        if let Some(since) = since {
            sum.and_where(Expr::col(table::Gateway::At).gt(since));
        }
        sum
    }

    /// The statement that records the write when both caps hold: a conditional insert, so the check
    /// and the row are one statement and two writes at once cannot both pass.
    fn recorded(
        reserving: Reserving,
        site: Id<Site>,
        (at, allowance): (i64, Allowance),
    ) -> Result<db::Statement, sea_query::error::Error> {
        let bytes = i64::try_from(reserving.bytes).unwrap_or(i64::MAX);
        let (build, key) = (reserving.build.to_string(), site.to_string());
        let used = |select: SelectStatement| Expr::from(SubQueryStatement::SelectStatement(select));
        let window = at.saturating_sub(i64::try_from(allowance.window.as_millis()).unwrap_or(i64::MAX));
        let mut select = Query::select();
        select
            .exprs([
                Expr::val(build.clone()),
                Expr::val(key.clone()),
                Expr::val(reserving.blob.to_string()),
                Expr::val(bytes),
                Expr::val(at),
            ])
            .and_where(
                used(Self::written(table::Gateway::BuildId, &build, None))
                    .add(bytes)
                    .lte(i64::try_from(allowance.build).unwrap_or(i64::MAX)),
            )
            .and_where(
                used(Self::written(table::Gateway::SiteId, &key, Some(window)))
                    .add(bytes)
                    .lte(i64::try_from(allowance.tenant).unwrap_or(i64::MAX)),
            );
        let mut insert = Query::insert();
        insert
            .into_table(table::Gateway::Table)
            .columns([
                table::Gateway::BuildId,
                table::Gateway::SiteId,
                table::Gateway::Blob,
                table::Gateway::Bytes,
                table::Gateway::At,
            ])
            .select_from(select)?
            .on_conflict(
                OnConflict::columns([table::Gateway::BuildId, table::Gateway::Blob])
                    .update_columns([table::Gateway::Bytes, table::Gateway::At])
                    .to_owned(),
            );
        Ok(insert.into())
    }

    /// The statement that queues the blob as pending for the collector of 0150, when the
    /// statement before it recorded the write: the blob is deleted after the grace unless a
    /// deploy or a preview names it, and a deploy that does takes it off the queue.
    fn pending(reserving: Reserving, site: Id<Site>, at: i64) -> Result<db::Statement, sea_query::error::Error> {
        let recorded = Query::select()
            .expr(Expr::val(1_i64))
            .from(table::Gateway::Table)
            .and_where(Expr::col(table::Gateway::BuildId).eq(reserving.build.to_string()))
            .and_where(Expr::col(table::Gateway::Blob).eq(reserving.blob.to_string()))
            .and_where(Expr::col(table::Gateway::At).eq(at))
            .to_owned();
        let mut select = Query::select();
        select
            .exprs([
                Expr::val(site.to_string()),
                Expr::val(reserving.blob.to_string()),
                Expr::val(i64::try_from(reserving.bytes).unwrap_or(i64::MAX)),
                Expr::val(at),
            ])
            .and_where(Expr::exists(recorded));
        let mut insert = Query::insert();
        insert
            .into_table(table::Doomed::Table)
            .columns([table::Doomed::SiteId, table::Doomed::Blob, table::Doomed::Bytes, table::Doomed::Since])
            .select_from(select)?
            .on_conflict(
                OnConflict::columns([table::Doomed::SiteId, table::Doomed::Blob])
                    .update_columns([table::Doomed::Bytes, table::Doomed::Since])
                    .to_owned(),
            );
        Ok(insert.into())
    }

    /// The statement that forgets the writes older than the longest window.
    pub(crate) fn lapse(at: i64) -> db::Statement {
        let cutoff = at.saturating_sub(i64::try_from(Allowance::LONGEST.as_millis()).unwrap_or(i64::MAX));
        Query::delete()
            .from_table(table::Gateway::Table)
            .and_where(Expr::col(table::Gateway::At).lt(cutoff))
            .to_owned()
            .into()
    }
}

impl<P: Ports + 'static> Writes for Control<P> {
    type Error = Unwritable<P>;

    async fn tally(&self, build: BuildId, tenant: &blob::Tenant, since: u64) -> Result<Tally, Unwritable<P>> {
        let site = Self::site_of(tenant)?;
        let since = i64::try_from(since).unwrap_or(i64::MAX);
        let by_build = self.counted(Self::written(table::Gateway::BuildId, &build.to_string(), None)).await?;
        let by_site = self.counted(Self::written(table::Gateway::SiteId, &site.to_string(), Some(since))).await?;
        Ok(Tally { build: by_build, tenant: by_site })
    }

    async fn reserve(
        &self,
        reserving: Reserving,
        tenant: &blob::Tenant,
        (at, allowance): (u64, Allowance),
    ) -> Result<bool, Unwritable<P>> {
        let site = Self::site_of(tenant)?;
        let at = i64::try_from(at).unwrap_or(i64::MAX);
        let mut batch = vec![Self::recorded(reserving, site, (at, allowance)).map_err(Error::Statement)?];
        if reserving.fresh {
            batch.push(Self::pending(reserving, site, at).map_err(Error::Statement)?);
        }
        let outcomes = self.ports.db().batch(batch).await.map_err(Error::Db)?;
        Ok(outcomes.first().is_some_and(|outcome| outcome.changes > 0))
    }
}
