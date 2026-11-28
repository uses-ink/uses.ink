//! The machine's laws, over random sequences of what can happen to one handle's builds.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, reason = "tests stop at the first surprise")]

use std::time::Duration;

use build::{BuildId, Event, Trigger};
use proptest::prelude::*;
use uses_ink_edge_object_build::{
    Backoff, Cancelled, Cursor, Ending, Finished, Limits, Machine, Next, Outcome, Page, Reason, Refused, Start,
    Started, State, Time,
};

fn limits() -> Limits {
    Limits {
        lease: Duration::from_millis(100),
        wall: Duration::from_millis(350),
        attempts: 3,
        backoff: Backoff { base: Duration::from_millis(10), cap: Duration::from_millis(40) },
        ring: 4,
        page: 3,
    }
}

fn id(n: u8) -> BuildId {
    BuildId::from_bytes([n; 16])
}

fn event(n: u8) -> Event {
    Event::Started { build: id(n), trigger: Trigger::Manual, reference: None }
}

#[derive(Clone, Debug)]
enum Op {
    Start { build: u8, attempt: u32 },
    Emit { build: u8 },
    Beat { build: u8 },
    Finish { build: u8, outcome: u8 },
    Cancel { build: u8 },
    Reap,
    Read { build: u8, from: Option<u64> },
    Restore,
}

fn op() -> impl Strategy<Value = (u64, Op)> {
    let build = 0..3_u8;
    let step = 0..120_u64;
    (
        step,
        prop_oneof![
            (build.clone(), 0..5_u32).prop_map(|(build, attempt)| Op::Start { build, attempt }),
            build.clone().prop_map(|build| Op::Emit { build }),
            build.clone().prop_map(|build| Op::Beat { build }),
            (build.clone(), 0..3_u8).prop_map(|(build, outcome)| Op::Finish { build, outcome }),
            build.clone().prop_map(|build| Op::Cancel { build }),
            Just(Op::Reap),
            (build, proptest::option::of(0..40_u64)).prop_map(|(build, from)| Op::Read { build, from }),
            Just(Op::Restore),
        ],
    )
}

fn deadline(machine: &Machine) -> Option<Time> {
    machine.wake()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn one_build_at_a_time_and_every_bound_holds(ops in proptest::collection::vec(op(), 1..80)) {
        let mut machine = Machine::new(limits());
        let mut now = 1_000_u64;
        let mut next_seen = 0_u64;
        for (step, op) in ops {
            now += step;
            let at = Time(now);
            let before = *machine.state();
            match op {
                Op::Start { build, attempt } => {
                    let asked = Start { build: id(build), attempt, now: at };
                    let answer = machine.start(asked);
                    match answer {
                        Ok(Started::Fresh { .. }) => {
                            if let State::Running(run) = before {
                                // a build that ran was reaped first: it was past its end
                                prop_assert!(run.build == id(build) || deadline_passed(&run, at));
                            }
                            prop_assert!(attempt >= 1 && attempt <= limits().attempts);
                            let again = machine.start(asked);
                            prop_assert!(matches!(again, Ok(Started::Again { .. })), "{again:?}");
                        }
                        Ok(Started::Again { .. }) => {
                            prop_assert!(matches!(before, State::Running(run) if run.build == id(build)));
                        }
                        Err(Refused::Busy { running, until }) => {
                            prop_assert!(running != id(build));
                            prop_assert!(until > at);
                        }
                        Err(Refused::Exhausted { attempt: found }) => prop_assert!(found > limits().attempts),
                        Err(Refused::Uncounted) => prop_assert_eq!(attempt, 0),
                        Err(Refused::Waiting { until }) => prop_assert!(until > at),
                        Ok(_) | Err(_) => {}
                    }
                }
                Op::Emit { build } => {
                    let held = matches!(before, State::Running(run) if run.build == id(build));
                    prop_assert_eq!(machine.emit(id(build), event(build), at).is_ok(), held);
                }
                Op::Beat { build } => {
                    let held = matches!(before, State::Running(run) if run.build == id(build));
                    prop_assert_eq!(machine.beat(id(build), at).is_ok(), held);
                }
                Op::Finish { build, outcome } => {
                    let outcome = [Outcome::Succeeded, Outcome::Refused, Outcome::Failed][usize::from(outcome)];
                    if let Ok(finished) = machine.finish(id(build), outcome, at) {
                        match finished {
                            Finished::Failed(Next::Retry { after }) => {
                                prop_assert!(matches!(machine.state(), State::Waiting(w) if w.until == at.after(after)));
                            }
                            Finished::Failed(_) => prop_assert!(matches!(machine.state(), State::Ended(_))),
                            Finished::Over(_) => prop_assert!(matches!(machine.state(), State::Ended(_))),
                            _ => {}
                        }
                    }
                }
                Op::Cancel { build } => {
                    let answer = machine.cancel(id(build), at);
                    match answer {
                        Cancelled::Stopped | Cancelled::Withdrawn => prop_assert!(matches!(
                            machine.state(),
                            State::Ended(last) if last.build == id(build) && last.how == Ending::Failed(Reason::Cancelled)
                        )),
                        Cancelled::Already(_) | Cancelled::Unknown => prop_assert_eq!(*machine.state(), before),
                        _ => {}
                    }
                    // a cancelled build is never started again by a late delivery
                    if matches!(answer, Cancelled::Stopped | Cancelled::Withdrawn) {
                        let late = machine.start(Start { build: id(build), attempt: 1, now: at });
                        prop_assert!(matches!(late, Err(Refused::Ended { .. })), "{late:?}");
                    }
                }
                Op::Reap => {
                    let reaped = machine.reap(at);
                    if let Some(reaped) = reaped {
                        prop_assert!(matches!(before, State::Running(run) if run.build == reaped.build));
                        prop_assert!(!matches!(machine.state(), State::Running(_)));
                    }
                }
                Op::Read { build, from } => {
                    if let Page::Events { entries, next, .. } = machine.read(id(build), from.map(Cursor)) {
                        prop_assert!(entries.len() <= limits().page);
                        for pair in entries.windows(2) {
                            prop_assert_eq!(pair[0].seq + 1, pair[1].seq);
                        }
                        prop_assert!(next.0 <= machine.ring().next());
                    }
                }
                Op::Restore => {
                    let row = machine.row();
                    let restored = Machine::restore(limits(), row);
                    prop_assert_eq!(restored.row(), row);
                    machine = restored;
                }
            }
            prop_assert!(machine.ring().len() <= limits().ring);
            prop_assert!(machine.ring().next() >= next_seen);
            next_seen = machine.ring().next();
            if let State::Running(run) = machine.state() {
                prop_assert!(run.attempt >= 1 && run.attempt <= limits().attempts);
            }
            if let State::Waiting(wait) = machine.state() {
                prop_assert!(wait.attempt < limits().attempts);
            }
        }
    }

    #[test]
    fn a_silent_build_is_reaped_and_the_handle_is_free_again(attempt in 1..=3_u32, silence in 100..400_u64) {
        let mut machine = Machine::new(limits());
        let first = Start { build: id(1), attempt, now: Time(1_000) };
        let fresh = matches!(machine.start(first), Ok(Started::Fresh { .. }));
        prop_assert!(fresh);
        let busy = machine.start(Start { build: id(2), attempt: 1, now: Time(1_050) });
        let is_busy = matches!(busy, Err(Refused::Busy { .. }));
        prop_assert!(is_busy);
        let later = Time(1_000 + silence);
        let wake = deadline(&machine).unwrap();
        prop_assert!(wake <= later);
        let reaped = machine.reap(later).unwrap();
        prop_assert_eq!(reaped.build, id(1));
        prop_assert_eq!(matches!(reaped.next, Next::GiveUp), attempt == limits().attempts);
        let freed = machine.start(Start { build: id(2), attempt: 1, now: later }).is_ok();
        prop_assert!(freed);
    }

    #[test]
    fn a_log_that_overran_its_ring_says_it_was_cut(count in 5..40_u8) {
        let mut machine = Machine::new(limits());
        machine.start(Start { build: id(1), attempt: 1, now: Time(0) }).unwrap();
        for n in 0..count {
            machine.emit(id(1), event(n), Time(u64::from(n))).unwrap();
        }
        let oldest = u64::from(count) - 4;
        prop_assert_eq!(machine.read(id(1), Some(Cursor(0))), Page::Truncated { asked: Cursor(0), oldest: Cursor(oldest) });
        let Page::Events { entries, .. } = machine.read(id(1), None) else { panic!("no events") };
        prop_assert_eq!(entries.first().map(|entry| entry.seq), Some(oldest));
        prop_assert_eq!(machine.read(id(9), None), Page::Absent);
    }
}

fn deadline_passed(run: &uses_ink_edge_object_build::Run, now: Time) -> bool {
    now >= run.lease || now >= run.started.after(limits().wall)
}
