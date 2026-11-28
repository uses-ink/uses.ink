//! The gateway write ledger, as a migration after the labels'.

use db::{Migration, Statement};
use sea_query::{ForeignKey, IdenStatic, Index, Table};

use crate::table::{Gateway, Named, Site};
use crate::typed::Typed;

/// The migration that makes `gateway_write`: a row for each blob a build wrote through the blob
/// gateway, with the build, the site, its size and the time. The sums over it are the build's
/// counter and the tenant's counter over a window, so no second count can drift from the rows
/// (decision 0373).
#[derive(Clone, Copy, Debug)]
pub struct Counted;

impl Migration for Counted {
    const NUMBER: u32 = 331;
    const NAME: &'static str = "gateway_write";

    fn statements() -> Vec<Statement> {
        vec![
            Table::create()
                .table(Gateway::Table)
                .col(Typed::text(Gateway::BuildId))
                .col(Typed::text(Gateway::SiteId))
                .col(Typed::text(Gateway::Blob))
                .col(Typed::time(Gateway::Bytes))
                .col(Typed::time(Gateway::At))
                .primary_key(Index::create().col(Gateway::BuildId).col(Gateway::Blob))
                .foreign_key(ForeignKey::create().from(Gateway::Table, Gateway::SiteId).to(Site::Table, Site::Id))
                .into(),
            Index::create()
                .name(Named::GatewaySite.as_str())
                .table(Gateway::Table)
                .col(Gateway::SiteId)
                .col(Gateway::At)
                .into(),
        ]
    }
}
