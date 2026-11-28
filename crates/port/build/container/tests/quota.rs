//! The gateway's write caps (decision 0373): a body that would pass the build's cap or the
//! tenant's is refused before it is stored, with the status that says which, and every blob that
//! is written is recorded as fresh or held.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests stop at the first surprise")]

extern crate uses_ink_build_container as container;

use std::cell::RefCell;
use std::convert::Infallible;
use std::time::Duration;

use blob::{Blob, Tenant};
use blob_dir::Directory;
use build::{Allowance, BuildId, Meter, Reserving, Tally, Which, Writes};
use container::{Call, Gateway, GatewayLimits, Refusal, Reply};
use model::Hash;

const ALLOWANCE: Allowance = Allowance { build: 100, tenant: 150, window: Duration::from_hours(24) };

/// A ledger in memory: what was reserved, and whether the blob was fresh.
#[derive(Default)]
struct Ledger {
    rows: RefCell<Vec<(Reserving, u64)>>,
}

impl Writes for Ledger {
    type Error = Infallible;

    fn tally(
        &self,
        build: BuildId,
        _tenant: &Tenant,
        since: u64,
    ) -> impl std::future::Future<Output = Result<Tally, Infallible>> {
        let rows = self.rows.borrow();
        let sum =
            |keep: &dyn Fn(&(Reserving, u64)) -> bool| rows.iter().filter(|row| keep(row)).map(|(r, _)| r.bytes).sum();
        std::future::ready(Ok(Tally { build: sum(&|row| row.0.build == build), tenant: sum(&|row| row.1 > since) }))
    }

    fn reserve(
        &self,
        reserving: Reserving,
        _tenant: &Tenant,
        (at, allowance): (u64, Allowance),
    ) -> impl std::future::Future<Output = Result<bool, Infallible>> {
        let mut rows = self.rows.borrow_mut();
        let since = at.saturating_sub(u64::try_from(allowance.window.as_millis()).unwrap());
        let by_build: u64 = rows.iter().filter(|row| row.0.build == reserving.build).map(|row| row.0.bytes).sum();
        let by_tenant: u64 = rows.iter().filter(|row| row.1 > since).map(|row| row.0.bytes).sum();
        let fits = by_build + reserving.bytes <= allowance.build && by_tenant + reserving.bytes <= allowance.tenant;
        if fits {
            rows.push((reserving, at));
        }
        std::future::ready(Ok(fits))
    }
}

fn build(n: u8) -> BuildId {
    BuildId::from_bytes([n; 16])
}

fn gateway<'a>(
    folder: &tempfile::TempDir,
    ledger: &'a Ledger,
    by: u8,
) -> (Gateway<Directory, Meter<&'a Ledger>>, Directory) {
    let tenant: Tenant = "site-a".parse().unwrap();
    let meter = Meter::new(ledger, ALLOWANCE, (build(by), tenant.clone()), 1_000);
    let blobs = Directory::open(folder.path()).unwrap();
    (Gateway::gated(Directory::open(folder.path()).unwrap(), tenant, GatewayLimits { blob: 1_000 }, meter), blobs)
}

fn put(gateway: &Gateway<Directory, Meter<&Ledger>>, text: &str) -> Result<Reply, Refusal> {
    let call = Call::Put { hash: Hash::of(text), body: text.as_bytes().to_vec() };
    pollster::block_on(gateway.handle(call))
}

#[test]
fn a_build_that_writes_past_its_cap_is_cut_off_with_413_and_nothing_is_stored() {
    let folder = tempfile::tempdir().unwrap();
    let ledger = Ledger::default();
    let (gateway, blobs) = gateway(&folder, &ledger, 1);
    assert!(matches!(put(&gateway, &"a".repeat(60)), Ok(Reply::Stored { created: true })));
    let room = pollster::block_on(gateway.room()).unwrap();
    assert_eq!((room.which, room.left()), (Which::Build, 40), "the egress handler cuts a body off at this");
    let refused = put(&gateway, &"b".repeat(41)).unwrap_err();
    assert!(matches!(refused, Refusal::Quota(over) if over.which == Which::Build && over.used == 60), "{refused}");
    assert_eq!(refused.status(), 413);
    let tenant: Tenant = "site-a".parse().unwrap();
    assert!(!pollster::block_on(blobs.exists(&tenant, Hash::of("b".repeat(41)))).unwrap(), "nothing was stored");
    assert!(put(&gateway, &"c".repeat(40)).is_ok(), "what fits is still taken");
    assert_eq!(ledger.rows.borrow().len(), 2);
}

#[test]
fn a_tenant_that_writes_past_its_window_is_refused_with_429() {
    let folder = tempfile::tempdir().unwrap();
    let ledger = Ledger::default();
    put(&gateway(&folder, &ledger, 1).0, &"a".repeat(90)).unwrap();
    let (second, _) = gateway(&folder, &ledger, 2);
    put(&second, &"b".repeat(50)).unwrap();
    let refused = put(&second, &"c".repeat(20)).unwrap_err();
    assert!(matches!(refused, Refusal::Quota(over) if over.which == Which::Tenant && over.used == 140), "{refused}");
    assert_eq!(refused.status(), 429);
    assert_eq!(ledger.rows.borrow().len(), 2, "the refused write is recorded nowhere");
}

#[test]
fn a_blob_the_store_holds_is_recorded_as_held_so_it_is_not_queued_for_collection() {
    let folder = tempfile::tempdir().unwrap();
    let ledger = Ledger::default();
    let (gateway, blobs) = gateway(&folder, &ledger, 1);
    let tenant: Tenant = "site-a".parse().unwrap();
    pollster::block_on(blobs.put(&tenant, Hash::of("held"), [b"held".to_vec()])).unwrap();
    assert!(matches!(put(&gateway, "held"), Ok(Reply::Stored { created: false })));
    assert!(matches!(put(&gateway, "new"), Ok(Reply::Stored { created: true })));
    let rows = ledger.rows.borrow();
    assert_eq!((rows[0].0.fresh, rows[1].0.fresh), (false, true));
}

#[test]
fn the_room_is_the_blob_limit_until_a_cap_is_tighter() {
    let folder = tempfile::tempdir().unwrap();
    let ledger = Ledger::default();
    let (gateway, _) = gateway(&folder, &ledger, 1);
    let room = pollster::block_on(gateway.room()).unwrap();
    assert_eq!((room.which, room.left()), (Which::Build, 100), "the build's cap is under the blob limit of 1000");
    let free =
        Gateway::new(Directory::open(folder.path()).unwrap(), "site-a".parse().unwrap(), GatewayLimits { blob: 8 });
    let room = pollster::block_on(free.room()).unwrap();
    assert_eq!(room.left(), 8);
    assert!(matches!(free.cut(room, 9), Refusal::TooLarge { size: 9, limit: 8 }));
    assert!(matches!(gateway.cut(pollster::block_on(gateway.room()).unwrap(), 101), Refusal::Quota(_)));
}

#[test]
fn a_refusal_is_the_typed_code_with_a_fix_and_a_cap_that_does_not_move() {
    let over = build::Over { which: Which::Build, cap: 100, used: 60 };
    assert_eq!(build::Over::CODE, "build.gateway.quota");
    assert!(model::Problem::CODES.contains(&build::Over::CODE), "the code is in the catalog");
    let body: serde_json::Value = serde_json::from_slice(&over.body()).unwrap();
    assert_eq!(body["problem"], "build.gateway.quota");
    assert!(body["fields"]["fix"].as_str().unwrap().contains("BUILD_WRITE_BYTES"));
    assert!(body["fields"]["reason"].as_str().unwrap().contains("60 of the 100"));
    let tenant = build::Over { which: Which::Tenant, ..over };
    assert!(tenant.fix().contains("TENANT_WRITE_BYTES"));
    assert_eq!(Allowance::DEFAULT.build, 512 << 20);
    assert_eq!(Allowance::DEFAULT.tenant, 2 << 30);
    assert!(Allowance { build: 0, ..Allowance::DEFAULT }.checked().is_err());
    assert!(Allowance { window: Duration::from_hours(24 * 8), ..Allowance::DEFAULT }.checked().is_err());
    assert!(Allowance::DEFAULT.checked().is_ok());
}
