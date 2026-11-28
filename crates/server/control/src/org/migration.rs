//! The organization tables, as a migration after the domain's.

use db::{Migration, Statement};
use sea_query::{ColumnDef, ForeignKey, IdenStatic, Index, Table};

use super::Role;
use crate::table::{Account, Allowed, Member, MemberLabel, Named, Org};
use crate::typed::Typed;

/// The migration that makes `org` and `member`. An organization is an account with a row in `org`;
/// a member is a person's account with a role the code names ([`Role`]), so no row holds a set of
/// rights and no custom role exists.
#[derive(Clone, Copy, Debug)]
pub struct Orged;

impl Migration for Orged {
    const NUMBER: u32 = 307;
    const NAME: &'static str = "org";

    fn statements() -> Vec<Statement> {
        vec![
            Table::create()
                .table(Org::Table)
                .col(ColumnDef::new(Org::Id).text().not_null().primary_key())
                .col(Typed::text(Org::Name))
                .col(Typed::time(Org::CreatedAt))
                .foreign_key(ForeignKey::create().from(Org::Table, Org::Id).to(Account::Table, Account::Id))
                .into(),
            Table::create()
                .table(Member::Table)
                .col(Typed::text(Member::OrgId))
                .col(Typed::text(Member::AccountId))
                .col(ColumnDef::new(Member::Role).text().not_null().check(Allowed::of(Member::Role, &Role::NAMES)))
                .col(Typed::time(Member::CreatedAt))
                .primary_key(Index::create().col(Member::OrgId).col(Member::AccountId))
                .foreign_key(ForeignKey::create().from(Member::Table, Member::OrgId).to(Org::Table, Org::Id))
                .foreign_key(
                    ForeignKey::create().from(Member::Table, Member::AccountId).to(Account::Table, Account::Id),
                )
                .into(),
            Index::create().name(Named::MemberAccount.as_str()).table(Member::Table).col(Member::AccountId).into(),
        ]
    }
}

/// The migration that lets an owner label a member when adding them: one line of what the owner
/// knows about the person. The control plane keeps no address of an account, so the label is all
/// a member list can say besides the account id. A label belongs to the seat, and is deleted with it.
#[derive(Clone, Copy, Debug)]
pub struct Labelled;

impl Migration for Labelled {
    const NUMBER: u32 = 312;
    const NAME: &'static str = "member_label";

    fn statements() -> Vec<Statement> {
        vec![
            Table::create()
                .table(MemberLabel::Table)
                .col(Typed::text(MemberLabel::OrgId))
                .col(Typed::text(MemberLabel::AccountId))
                .col(Typed::text(MemberLabel::Label))
                .primary_key(Index::create().col(MemberLabel::OrgId).col(MemberLabel::AccountId))
                .foreign_key(ForeignKey::create().from(MemberLabel::Table, MemberLabel::OrgId).to(Org::Table, Org::Id))
                .foreign_key(
                    ForeignKey::create()
                        .from(MemberLabel::Table, MemberLabel::AccountId)
                        .to(Account::Table, Account::Id),
                )
                .into(),
        ]
    }
}
