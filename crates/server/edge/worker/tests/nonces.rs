//! The nonce store's suite against the object's logic, and the boot rule the suite does not cover.

#![allow(clippy::unwrap_used, reason = "tests stop at the first surprise")]

extern crate uses_ink_edge_worker as edge_worker;

use edge_api::{Claimed, Claiming, NonceCase, Nonces, Released};
use edge_worker::{Act, Answer, Serving, Told, Wire};
use sig::{KeyId, Nonce};

#[test]
fn the_object_passes_every_case() {
    for case in NonceCase::ALL {
        pollster::block_on(case.run(&Serving::new(0, NonceCase::WINDOW), 1_000));
    }
}

#[test]
fn a_rebuilt_object_refuses_what_was_created_before_it_was_built() {
    let serving = Serving::new(5_000, 60);
    let claim = |created: u64, now: u64| Claiming {
        key: KeyId::new([9; 16]),
        nonce: Nonce::new([9; 16]),
        until: created + 60,
        now,
        most: 4,
    };
    assert_eq!(pollster::block_on(serving.claim(claim(5_010, 5_020))).unwrap(), Claimed::Quiet { seconds: 40 });
    assert_eq!(pollster::block_on(serving.claim(claim(5_060, 5_061))).unwrap(), Claimed::Fresh);
}

#[test]
fn the_wire_round_trips_and_a_stranger_body_is_refused() {
    let serving = Serving::new(0, 60);
    let wire = Wire { act: Act::Claim, key: [1; 16], nonce: [2; 16], until: 2_060, now: 2_000, most: 3 };
    let body = serde_json::to_vec(&wire).unwrap();
    let first: Told = serde_json::from_slice(&serving.handle(&body).unwrap()).unwrap();
    let second: Told = serde_json::from_slice(&serving.handle(&body).unwrap()).unwrap();
    assert_eq!((first, second), (Told::Claimed(Answer::Fresh), Told::Claimed(Answer::Replay)));
    let refused = serving.handle(b"{\"key\":1}").unwrap_err();
    assert_eq!(refused.to_string(), "the body is not a nonce claim");
}

#[test]
fn a_release_over_the_wire_frees_the_pair_and_an_old_body_is_a_claim() {
    let serving = Serving::new(0, 60);
    let wire = Wire { act: Act::Claim, key: [1; 16], nonce: [2; 16], until: 2_060, now: 2_000, most: 3 };
    let told = |wire: &Wire| -> Told {
        serde_json::from_slice(&serving.handle(&serde_json::to_vec(wire).unwrap()).unwrap()).unwrap()
    };
    assert_eq!(told(&wire), Told::Claimed(Answer::Fresh));
    assert_eq!(told(&Wire { act: Act::Release, ..wire }), Told::Released);
    assert_eq!(told(&wire), Told::Claimed(Answer::Fresh));
    let old = br#"{"key":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],"nonce":[3,3,3,3,3,3,3,3,3,3,3,3,3,3,3,3],"until":2060,"now":2000,"most":3}"#;
    let answered = Told::read(&serving.handle(old).unwrap()).unwrap();
    assert_eq!(answered, Told::Claimed(Answer::Fresh));
}

/// The body of a Worker from before the field `act`: what it reads of an answer is the bare answer.
const OLD_CLAIM: &[u8] = br#"{"key":[5,5,5,5,5,5,5,5,5,5,5,5,5,5,5,5],"nonce":[6,6,6,6,6,6,6,6,6,6,6,6,6,6,6,6],"until":2060,"now":2000,"most":3}"#;

#[test]
fn an_old_worker_gets_the_bare_answer_it_reads() {
    let serving = Serving::new(0, 60);
    let first: Answer = serde_json::from_slice(&serving.handle(OLD_CLAIM).unwrap()).unwrap();
    let second: Answer = serde_json::from_slice(&serving.handle(OLD_CLAIM).unwrap()).unwrap();
    assert_eq!((first, second), (Answer::Fresh, Answer::Replay));
}

#[test]
fn the_worker_always_writes_act_and_the_object_ignores_a_field_it_does_not_know() {
    let wire = Wire { act: Act::Claim, key: [7; 16], nonce: [8; 16], until: 2_060, now: 2_000, most: 3 };
    let written: serde_json::Value = serde_json::to_value(wire).unwrap();
    assert_eq!(written["act"], "claim");
    assert_eq!(serde_json::to_value(Wire { act: Act::Release, ..wire }).unwrap()["act"], "release");
    let mut later = written;
    later["a_field_of_a_later_version"] = serde_json::json!({ "nested": [1, 2, 3] });
    let serving = Serving::new(0, 60);
    let told = Told::read(&serving.handle(&serde_json::to_vec(&later).unwrap()).unwrap()).unwrap();
    assert_eq!(told, Told::Claimed(Answer::Fresh));
}

/// What an object from before releases does with a body: reads the fields it knows, whatever else
/// the body says, and answers a bare answer. The body of a release is a claim to it.
#[derive(serde::Deserialize)]
struct OldBody {
    key: [u8; 16],
    nonce: [u8; 16],
}

#[test]
fn an_old_object_reads_a_release_body_as_a_claim_and_the_worker_reads_that_as_kept() {
    let wire = Wire { act: Act::Release, key: [9; 16], nonce: [4; 16], until: 2_060, now: 2_000, most: 3 };
    let old: OldBody = serde_json::from_slice(&serde_json::to_vec(&wire).unwrap()).unwrap();
    assert_eq!((old.key, old.nonce), ([9; 16], [4; 16]));
    // what the old object answers a claim with: the bare answer, which is no `Told`
    let said = serde_json::to_vec(&Answer::Replay).unwrap();
    let told = Told::read(&said).unwrap();
    assert_eq!(told, Told::Claimed(Answer::Replay));
    assert_eq!(told.released(), Released::Kept);
    assert_eq!(told.claimed(), Some(Claimed::Replay));
    assert_eq!(Told::Released.released(), Released::Done);
    assert_eq!(Told::Released.claimed(), None);
    assert!(Told::read(b"[1]").is_err());
}
