//! The build object's logic over a builder that says a few events: the live log is the stored
//! format, an attempt is taken once, and a handle never holds two.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unused_async_trait_impl,
    clippy::cast_possible_truncation,
    reason = "tests stop at the first surprise"
)]

use blob::Tenant;
use build::{Build, BuildId, Event, Events, Outcome, Request, Source, Status, Trigger};
use clock::Manual;
use edge_object_build::{Limits, Outcome as Ended, Time};
use jiff::Timestamp;
use model::ExternalUrl;
use uses_ink_edge_worker::{Begin, Building, Log, Streamed, Taken};

/// A builder that starts, renders nothing and finishes.
struct Saying;

impl Build for Saying {
    type Error = std::convert::Infallible;

    async fn run(&self, request: &Request, events: &mut impl Events) -> Result<Outcome, build::Error<Self::Error>> {
        events.event(Event::Started { build: request.build, trigger: request.trigger, reference: None });
        events.event(Event::Finished { status: Status::Refused, wall: std::time::Duration::ZERO });
        Ok(Outcome::Refused)
    }
}

fn id(n: u8) -> BuildId {
    BuildId::from_bytes([n; 16])
}

fn request(n: u8) -> Request {
    Request {
        build: id(n),
        tenant: "site-a".parse::<Tenant>().unwrap(),
        trigger: Trigger::Push,
        source: Source::Upload,
        pin: None,
        base: ExternalUrl::parse("https://cstef.uses.ink").unwrap(),
    }
}

fn begin(n: u8, attempt: u32) -> Begin {
    Begin { build: id(n), delivery: u64::from(n), attempt }
}

#[test]
fn what_a_builder_says_is_in_the_live_log_as_the_stored_log_writes_it() {
    let building = Building::new(Limits::DEFAULT);
    let clock = Manual::new(Timestamp::from_millisecond(1_000).unwrap(), 0);
    assert_eq!(building.begin(begin(1, 1), Time(1_000)), Taken::Accepted { reaped: None });
    let streamed = Streamed::new(Saying, &building, &clock);
    let mut kept: Vec<Event> = Vec::new();
    let outcome = pollster::block_on(streamed.run(&request(1), &mut kept)).unwrap();
    assert!(matches!(outcome, Outcome::Refused));
    let mut stored = Vec::new();
    for event in &kept {
        serde_json::to_writer(&mut stored, event).unwrap();
        stored.push(b'\n');
    }
    let Log::Lines { body, next, ended } = building.read(id(1), None) else { panic!("no lines") };
    assert_eq!(String::from_utf8(body).unwrap(), String::from_utf8(stored).unwrap());
    assert_eq!(next, 2);
    assert!(!ended, "the object has not been told the attempt is over");
    building.done(id(1), Ended::Refused, Time(2_000)).unwrap();
    assert!(matches!(building.read(id(1), Some(2)), Log::Lines { ended: true, .. }));
}

#[test]
fn a_second_build_waits_and_a_redelivery_is_not_a_second_run() {
    let building = Building::new(Limits::DEFAULT);
    assert!(matches!(building.begin(begin(1, 1), Time(0)), Taken::Accepted { .. }));
    assert_eq!(building.begin(begin(1, 1), Time(1)), Taken::Again);
    assert!(matches!(building.begin(begin(2, 1), Time(2)), Taken::Busy { .. }));
    assert_eq!(building.begin(begin(3, 4), Time(2)), Taken::Exhausted { attempt: 4 });
    assert!(matches!(building.read(id(9), None), Log::Absent));
}

#[test]
fn an_object_rebuilt_from_its_row_says_a_reader_was_cut() {
    let limits = Limits::DEFAULT;
    let building = Building::new(limits);
    building.begin(begin(1, 1), Time(0));
    let clock = Manual::new(Timestamp::from_millisecond(0).unwrap(), 0);
    let mut live = building.live(id(1), &clock);
    live.event(Event::Started { build: id(1), trigger: Trigger::Push, reference: None });
    let rebuilt = Building::restore(limits, building.row());
    assert_eq!(rebuilt.row(), building.row());
    assert_eq!(rebuilt.read(id(1), Some(0)), Log::Cut { asked: 0, oldest: 1 });
    assert!(rebuilt.reap(Time(limits.lease.as_millis() as u64 + 1)).is_some());
}

#[test]
fn settings_read_their_variables_and_refuse_what_cannot_be() {
    use std::collections::HashMap;
    use std::time::Duration;
    use uses_ink_edge_worker::{Settings, Unset, Vars};

    struct Map(HashMap<&'static str, &'static str>);
    impl Vars for Map {
        fn var(&self, name: &str) -> Option<String> {
            self.0.get(name).map(ToString::to_string)
        }
    }
    let none = Settings::read(&Map(HashMap::new()), 3).unwrap();
    assert_eq!(none.limits.attempts, 3);
    assert_eq!(none.hold, none.limits.wall + Settings::MARGIN);
    assert_eq!((none.sites, none.batch), (Settings::SITES, Settings::BATCH));
    let sized = Settings::read(&Map(HashMap::from([("WATCH_SITES", "5"), ("BUILD_BATCH", "2")])), 3).unwrap();
    assert_eq!((sized.sites, sized.batch), (5, 2));
    assert!(matches!(
        Settings::read(&Map(HashMap::from([("WATCH_SITES", "many")])), 3),
        Err(Unset::Number { name: "WATCH_SITES", .. })
    ));
    let set =
        Settings::read(&Map(HashMap::from([("BUILD_LEASE", "10"), ("BUILD_WALL", "20"), ("BUILD_RING", "8")])), 3)
            .unwrap();
    assert_eq!(
        (set.limits.lease, set.limits.wall, set.limits.ring),
        (Duration::from_secs(10), Duration::from_secs(20), 8)
    );
    let words = Settings::read(&Map(HashMap::from([("BUILD_LEASE", "soon")])), 3);
    assert!(matches!(words, Err(Unset::Number { name: "BUILD_LEASE", .. })));
    let short = Settings::read(&Map(HashMap::from([("BUILD_LEASE", "30"), ("BUILD_WALL", "10")])), 3);
    assert!(matches!(short, Err(Unset::Limits(_))));
}
