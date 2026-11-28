//! What builds wrote through the blob gateway (decision 0373): the counters are sums over the
//! ledger, a write that would pass a cap is refused and recorded nowhere, and a blob a failed
//! build wrote is collected after the grace while a published build's stays.

use std::time::Duration;

use blob::{Blob, Tenant};
use build::{Allowance, BuildId, Meter, Metered, Which, Writes};
use control::Ports as _;
use control::table::{Doomed, Gateway};
use model::Hash;

use crate::world::{World, at};

const GRACE: Duration = Duration::from_mins(10);
const ALLOWANCE: Allowance = Allowance { build: 100, tenant: 150, window: Duration::from_hours(24) };

fn build(n: u8) -> BuildId {
    BuildId::from_bytes([n; 16])
}

fn millis(n: i64) -> u64 {
    u64::try_from(at(n).as_millisecond()).unwrap()
}

type Refused = Metered<control::Unwritable<crate::world::Wired>>;

/// What the gateway does with a PUT of `text` by `build` at `n` seconds: ask, then store.
fn put(world: &World, site: &control::Site, (by, n): (u8, i64), text: &str) -> Result<(), Refused> {
    let tenant = Tenant::try_from(site.id).unwrap();
    let meter = Meter::new(&world.control, ALLOWANCE, (build(by), tenant.clone()), millis(n));
    let hash = Hash::of(text);
    let fresh = !world.run(world.control.ports().blob().exists(&tenant, hash)).unwrap();
    world.run(meter.admit(hash, text.len() as u64, fresh))?;
    world.run(world.control.ports().blob().put(&tenant, hash, [text.as_bytes().to_vec()])).unwrap();
    Ok(())
}

fn held(world: &World, site: &control::Site, text: &str) -> bool {
    let tenant = Tenant::try_from(site.id).unwrap();
    world.run(world.control.ports().blob().exists(&tenant, Hash::of(text))).unwrap()
}

#[test]
fn the_counters_are_sums_over_the_ledger() {
    let world = World::new();
    let site = world.site("cstef");
    put(&world, &site, (1, 10), &"a".repeat(30)).unwrap();
    put(&world, &site, (1, 11), &"b".repeat(20)).unwrap();
    put(&world, &site, (2, 12), &"c".repeat(40)).unwrap();
    let tenant = Tenant::try_from(site.id).unwrap();
    let tally = world.run(world.control.tally(build(1), &tenant, millis(0))).unwrap();
    assert_eq!((tally.build, tally.tenant), (50, 90));
    let meter = Meter::new(&world.control, ALLOWANCE, (build(1), tenant), millis(13));
    let room = world.run(meter.room()).unwrap();
    assert_eq!((room.which, room.cap, room.used, room.left()), (Which::Build, 100, 50, 50), "the tighter cap");
}

#[test]
fn a_write_past_the_builds_cap_is_refused_and_recorded_nowhere() {
    let world = World::new();
    let site = world.site("cstef");
    put(&world, &site, (1, 10), &"a".repeat(60)).unwrap();
    let refused = put(&world, &site, (1, 11), &"b".repeat(41)).unwrap_err();
    let Metered::Over(over) = refused else { panic!("not over: {refused}") };
    assert_eq!((over.which, over.cap, over.used, over.status()), (Which::Build, 100, 60, 413));
    assert!(!held(&world, &site, &"b".repeat(41)), "nothing was stored");
    assert_eq!(world.count(Gateway::Table), 1, "nothing was recorded");
    put(&world, &site, (1, 12), &"c".repeat(40)).unwrap();
}

#[test]
fn a_write_past_the_tenants_window_is_refused_until_the_window_passes() {
    let world = World::new();
    let site = world.site("cstef");
    put(&world, &site, (1, 10), &"a".repeat(90)).unwrap();
    put(&world, &site, (2, 11), &"b".repeat(50)).unwrap();
    let refused = put(&world, &site, (3, 12), &"c".repeat(20)).unwrap_err();
    let Metered::Over(over) = refused else { panic!("not over: {refused}") };
    assert_eq!((over.which, over.cap, over.used, over.status()), (Which::Tenant, 150, 140, 429));
    // a day and a bit later the first two writes are out of the window
    put(&world, &site, (3, 10 + 24 * 3600 + 2), &"c".repeat(20)).unwrap();
}

#[test]
fn a_blob_a_failed_build_wrote_is_collected_after_the_grace_and_a_published_builds_stays() {
    let world = World::new().under(control::Policy::DEFAULT.graced(GRACE));
    let site = world.site("cstef");
    put(&world, &site, (1, 10), "orphan").unwrap();
    put(&world, &site, (2, 10), "kept").unwrap();
    assert_eq!(world.count(Doomed::Table), 2, "each fresh blob is pending");
    let manifest = world.stage(&site, &[("/", "kept")]);
    world.run(world.control.deploy(control::NewDeploy { site: site.id, manifest, build: None, at: at(20) })).unwrap();
    assert_eq!(world.count(Doomed::Table), 1, "recording the deploy takes its blobs off the queue");
    world.run(world.control.reap(at(10 + 599))).unwrap();
    assert!(held(&world, &site, "orphan"), "the grace has not passed");
    let swept = world.run(world.control.reap(at(10 + 600))).unwrap();
    assert_eq!(swept.blobs, 1);
    assert!(!held(&world, &site, "orphan"), "a failed build leaks nothing");
    assert!(held(&world, &site, "kept"), "a published build's blob stays");
}

#[test]
fn a_blob_the_store_held_is_not_queued_and_the_ledger_is_forgotten_with_its_site() {
    let world = World::new().under(control::Policy::DEFAULT.graced(GRACE));
    let site = world.site("cstef");
    drop(world.stage(&site, &[("/", "shared")]));
    put(&world, &site, (1, 10), "shared").unwrap();
    assert_eq!(world.count(Doomed::Table), 0, "a blob already held is nobody's to collect");
    assert_eq!(world.count(Gateway::Table), 1);
    world.run(world.control.remove_site(site.id, at(100))).unwrap();
    assert_eq!(world.count(Gateway::Table), 0, "a removed site leaves no ledger");
}

#[test]
fn the_reaper_forgets_writes_older_than_the_longest_window() {
    let world = World::new();
    let site = world.site("cstef");
    put(&world, &site, (1, 10), "old").unwrap();
    world.run(world.control.reap(at(10 + 3600))).unwrap();
    assert_eq!(world.count(Gateway::Table), 1);
    world.run(world.control.reap(at(10 + 8 * 24 * 3600))).unwrap();
    assert_eq!(world.count(Gateway::Table), 0);
}
