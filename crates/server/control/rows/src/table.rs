//! The control plane's tables and columns as typed identifiers. Every statement names a table or
//! a column through one of these, so a misspelling is a compile error and the schema has one
//! definition.

use sea_query::{Expr, ExprTrait, IdenStatic, IntoColumnRef};

/// `account`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "account"]
pub enum Account {
    Table,
    Id,
    CreatedAt,
}

/// `site`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "site"]
pub enum Site {
    Table,
    Id,
    AccountId,
    Handle,
    State,
    CreatedAt,
}

/// `source`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "source"]
pub enum Source {
    Table,
    SiteId,
    Kind,
    Locator,
    Revision,
}

/// `tombstone`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "tombstone"]
pub enum Tombstone {
    Table,
    Handle,
    SiteId,
    RemovedAt,
}

/// `deploy`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "deploy"]
pub enum Deploy {
    Table,
    SiteId,
    Id,
    CreatedAt,
    JobId,
    Files,
    Bytes,
}

/// `site_live`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "site_live"]
pub enum Live {
    Table,
    SiteId,
    DeployId,
    PreviousId,
    Paused,
    SetAt,
}

/// `publication`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "publication"]
pub enum Publication {
    Table,
    Seq,
    SiteId,
    DeployId,
    PreviousId,
    Cause,
    At,
}

/// `job`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "job"]
pub enum Job {
    Table,
    Id,
    SiteId,
    Trigger,
    State,
    RequestedAt,
    FinishedAt,
    DeployId,
    Log,
}

/// `credential`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "credential"]
pub enum Credential {
    Table,
    Id,
    SiteId,
    Kind,
    Sealed,
    CreatedAt,
}

/// `event`.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "event"]
pub enum Event {
    Table,
    Seq,
    SiteId,
    At,
    Name,
    Body,
}

/// `factor`: how an account proves it is itself. Only the magic link exists today.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "factor"]
pub enum Factor {
    Table,
    Id,
    AccountId,
    Kind,
    Address,
    CreatedAt,
}

/// `challenge`: one-time tokens that have been issued, stored as digests.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "challenge"]
pub enum Challenge {
    Table,
    Digest,
    Purpose,
    Address,
    AccountId,
    Slot,
    CreatedAt,
    ExpiresAt,
    UsedAt,
}

/// `session`: signed-in sessions, stored as digests of their secret.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "session"]
pub enum Session {
    Table,
    Id,
    Digest,
    AccountId,
    CreatedAt,
    SeenAt,
    ExpiresAt,
    LimitAt,
    RevokedAt,
}

/// `session_label`: what a person calls a session, such as the device it is on. A session has at
/// most one, and the row ends with the session.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "session_label"]
pub enum SessionLabel {
    Table,
    SessionId,
    Label,
}

/// `passkey`: a WebAuthn credential of an account.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "passkey"]
pub enum Passkey {
    Table,
    Id,
    AccountId,
    CredentialId,
    PublicKey,
    SignCount,
    BackupEligible,
    BackupState,
    Transports,
    Label,
    CreatedAt,
    LastUsedOn,
}

/// `passkey_session`: which passkey signed a session in, so removing the passkey ends it.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "passkey_session"]
pub enum PasskeySession {
    Table,
    SessionId,
    PasskeyId,
}

/// `ceremony`: a registration or a sign-in that was started, by the digest of its cookie.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "ceremony"]
pub enum Ceremony {
    Table,
    Digest,
    Flow,
    AccountId,
    State,
    ExpiresAt,
}

/// `recovery_code`: the digest of one of an account's recovery codes, and when it was spent.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "recovery_code"]
pub enum RecoveryCode {
    Table,
    Id,
    Digest,
    AccountId,
    CreatedAt,
    UsedAt,
}

/// `auth_config`: the relying party id the first passkey was made under.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "auth_config"]
pub enum AuthConfig {
    Table,
    Slot,
    RpId,
}

/// `seen`: the commit of a site's source the watch queued a build for last.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "key"]
pub enum Key {
    Table,
    Id,
    AccountId,
    Kind,
    KeyType,
    PublicKey,
    Label,
    Rights,
    ScopeKind,
    SiteId,
    CreatedAt,
    ApprovedBy,
    ExpiresAt,
    LastUsedOn,
    RevokedAt,
    RevokedWhy,
}

#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "enrolment"]
pub enum Enrolment {
    Table,
    Id,
    UserCode,
    KeyId,
    KeyType,
    PublicKey,
    Label,
    Purpose,
    SiteId,
    Rights,
    Lifetime,
    State,
    CreatedAt,
    ExpiresAt,
    ApprovedBy,
    ApprovedAt,
}

#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "auth_event"]
pub enum AuthEvent {
    Table,
    Seq,
    AccountId,
    KeyId,
    At,
    Name,
    Body,
}

/// `bundle`: the uploaded tree a build of a push reads.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "bundle"]
pub enum Bundle {
    Table,
    JobId,
    SiteId,
    Tree,
}

#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "seen"]
pub enum Seen {
    Table,
    SiteId,
    Head,
    At,
}

/// `hold`: a handle that no site holds but that is not free: held for a time after its site left
/// it, or for good when its owner was verified.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "hold"]
pub enum Hold {
    Table,
    Handle,
    SiteId,
    Why,
    Until,
    At,
}

/// `abuse_report`: what a stranger told the operator about a site.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "abuse_report"]
pub enum Report {
    Table,
    Id,
    Handle,
    Kind,
    Detail,
    Contact,
    State,
    At,
}

/// `suspension`: a site the operator took down, and why.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "suspension"]
pub enum Suspension {
    Table,
    SiteId,
    Kind,
    By,
    ReportId,
    At,
}

/// `removal`: a removal that has begun and not finished, with what it has counted so far.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "removal"]
pub enum Removal {
    Table,
    SiteId,
    AccountId,
    Handle,
    Deploys,
    Builds,
    Credentials,
    Blobs,
    Bytes,
}

/// `preview`: a labelled deploy of a branch that is not the site's, served at its own address
/// until it expires.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "preview"]
pub enum Preview {
    Table,
    SiteId,
    Slug,
    DeployId,
    Files,
    Bytes,
    CreatedAt,
    ExpiresAt,
}

/// `doomed`: a blob no deploy and no preview names, queued for deletion until its grace is over
/// (decision 0150).
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "doomed"]
pub enum Doomed {
    Table,
    SiteId,
    Blob,
    Bytes,
    Since,
}

/// `gateway_write`: a blob a build wrote through the blob gateway, with the build and the site
/// whose tenant it was written under, the size and the time (decision 0373). A sum over these rows
/// is what a build and a tenant have written.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "gateway_write"]
pub enum Gateway {
    Table,
    BuildId,
    SiteId,
    Blob,
    Bytes,
    At,
}

/// `pin`: the branch and commit a preview build reads (decision 0101's neighbour, 0091): a row
/// for each build of a branch, and none for a build of the site's own source.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "pin"]
pub enum Pin {
    Table,
    JobId,
    SiteId,
    Branch,
    Revision,
}

/// `domain`: a name a site has proved it controls, served as that site (decision 0093).
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "domain"]
pub enum Domain {
    Table,
    Name,
    SiteId,
    ProvenAt,
}

/// `domain_proof`: what a proved name was proved with, and whether it still is (decision 0151).
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "domain_proof"]
pub enum Proof {
    Table,
    Name,
    SiteId,
    Token,
    CheckedAt,
    LapsedAt,
}

/// `domain_claim`: a name a site has asked to prove, with the token its TXT record must carry.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "domain_claim"]
pub enum Claim {
    Table,
    Name,
    SiteId,
    Token,
    CreatedAt,
}

/// `repo_claim`: a repository a site asked to prove it controls, and the site that proved it
/// (decision 0160).
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "repo_claim"]
pub enum Repo {
    Table,
    Repo,
    SiteId,
    Challenge,
    SecretId,
    CreatedAt,
    ProvenAt,
    Owned,
}

/// `org`: an account that is an organization, with a name for people to read.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "org"]
pub enum Org {
    Table,
    Id,
    Name,
    CreatedAt,
}

/// `member`: a person's role in an organization.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "member"]
pub enum Member {
    Table,
    OrgId,
    AccountId,
    Role,
    CreatedAt,
}

/// `member_label`: what an organization's owner called a member when adding them.
#[derive(Clone, Copy, Debug, IdenStatic)]
#[iden = "member_label"]
pub enum MemberLabel {
    Table,
    OrgId,
    AccountId,
    Label,
}

/// SQLite's row number, which orders rows that tie on a column.
#[derive(Clone, Copy, Debug, IdenStatic)]
pub enum Row {
    Rowid,
}

/// The row an upsert proposed, which `ON CONFLICT` can read.
#[derive(Clone, Copy, Debug, IdenStatic)]
pub enum Excluded {
    Table,
}

/// Columns a select makes up.
#[derive(Clone, Copy, Debug, IdenStatic)]
pub enum Computed {
    Live,
    Deploys,
    Builds,
    Credentials,
    Count,
}

/// The names of the indexes.
#[derive(Clone, Copy, Debug, IdenStatic)]
pub enum Named {
    SiteAccount,
    JobSite,
    CredentialSite,
    EventSite,
    ChallengeExpires,
    SessionAccount,
    SessionExpires,
    KeyAccount,
    EnrolmentExpires,
    AuthEventAccount,
    PasskeyAccount,
    CeremonyExpires,
    RecoveryAccount,
    DomainSite,
    ClaimSite,
    RepoSite,
    RepoOwned,
    MemberAccount,
    GatewaySite,
}

/// The values a text column may hold, as a `CHECK`: the schema is built from the names the code
/// reads back, so the two cannot drift.
#[derive(Clone, Copy, Debug)]
pub struct Allowed;

impl Allowed {
    /// `column IN (names)`.
    pub fn of<C: IntoColumnRef, T>(column: C, names: &[(&'static str, T)]) -> Expr {
        Expr::col(column).is_in(names.iter().map(|(name, _)| *name))
    }
}
