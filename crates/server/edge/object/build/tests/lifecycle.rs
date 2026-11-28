//! One build's life, read as a story: retries with a growing wait, then the row that stays.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, reason = "tests stop at the first surprise")]

use std::time::Duration;

use build::{BuildId, Event, Status, Trigger};
use uses_ink_edge_object_build::{
    Cancelled, Ending, Finished, Limits, Machine, Next, Outcome, Page, Reason, Refused, Start, Started, State, Time,
};

fn id(n: u8) -> BuildId {
    BuildId::from_bytes([n; 16])
}

fn at(second: u64) -> Time {
    Time(second * 1_000)
}

#[test]
fn a_failing_build_waits_longer_each_time_then_leaves_a_row() {
    let limits = Limits::DEFAULT;
    let mut machine = Machine::new(limits);
    let mut now = 0;
    let mut waits = Vec::new();
    for attempt in 1..=limits.attempts {
        let started = machine.start(Start { build: id(1), attempt, now: at(now) });
        assert!(matches!(started, Ok(Started::Fresh { .. })), "{started:?}");
        match machine.finish(id(1), Outcome::Failed, at(now + 1)).unwrap() {
            Finished::Failed(Next::Retry { after }) => {
                waits.push(after);
                let early = machine.start(Start { build: id(1), attempt: attempt + 1, now: at(now + 2) });
                assert!(matches!(early, Err(Refused::Waiting { .. })), "{early:?}");
                now += 1 + after.as_secs();
            }
            Finished::Failed(_) => {
                assert_eq!(attempt, limits.attempts);
                let State::Ended(last) = machine.state() else { panic!("{:?}", machine.state()) };
                assert_eq!(last.how, Ending::Failed(Reason::Errored));
                assert_eq!(last.attempt, limits.attempts);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(waits, [Duration::from_secs(30), Duration::from_secs(60)]);
}

#[test]
fn the_log_ends_with_finished_and_a_late_reader_sees_where_it_ends() {
    let mut machine = Machine::new(Limits::DEFAULT);
    machine.start(Start { build: id(1), attempt: 1, now: at(0) }).unwrap();
    machine.emit(id(1), Event::Started { build: id(1), trigger: Trigger::Push, reference: None }, at(1)).unwrap();
    machine.finish(id(1), Outcome::Succeeded, at(2)).unwrap();
    let Page::Events { entries, next, ended } = machine.read(id(1), None) else { panic!("no events") };
    assert!(ended);
    assert_eq!(entries.len(), 2);
    assert!(matches!(entries[1].event, Event::Finished { status: Status::Succeeded, .. }));
    assert_eq!(next.0, 2);
}

#[test]
fn a_build_that_beats_forever_is_reaped_at_its_wall_time() {
    let limits = Limits::DEFAULT;
    let mut machine = Machine::new(limits);
    machine.start(Start { build: id(1), attempt: 1, now: at(0) }).unwrap();
    let mut now = 0;
    while now < limits.wall.as_secs() + 60 {
        now += 100;
        if machine.beat(id(1), at(now)).is_err() {
            break;
        }
        if let Some(reaped) = machine.reap(at(now)) {
            assert_eq!(reaped.why, Reason::WallExceeded);
            return;
        }
    }
    panic!("a build that beats forever was never reaped");
}

#[test]
fn cancel_of_a_running_build_is_terminal() {
    let mut machine = Machine::new(Limits::DEFAULT);
    machine.start(Start { build: id(1), attempt: 1, now: at(0) }).unwrap();
    assert_eq!(machine.cancel(id(1), at(1)), Cancelled::Stopped);
    assert_eq!(machine.cancel(id(1), at(2)), Cancelled::Already(Ending::Failed(Reason::Cancelled)));
    assert_eq!(machine.cancel(id(2), at(2)), Cancelled::Unknown);
}
