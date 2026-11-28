//! The nonce store's suite against the memory store.

#![allow(clippy::unwrap_used, reason = "tests stop at the first surprise")]

extern crate uses_ink_edge_api as edge_api;

use edge_api::{NonceCase, Remembered};

#[test]
fn memory_passes_every_case() {
    for case in NonceCase::ALL {
        pollster::block_on(case.run(&Remembered::new(), 1_000));
    }
}

#[test]
fn every_case_has_its_own_name() {
    let mut names: Vec<&str> = NonceCase::ALL.iter().map(|case| case.name()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), NonceCase::ALL.len());
    assert!(NonceCase::ALL.iter().all(|case| NonceCase::named(case.name()) == Some(*case)));
}

#[test]
fn a_released_nonce_can_be_claimed_again() {
    use edge_api::{Claimed, Claiming, Nonces, Released};
    use sig::{KeyId, Nonce};

    let store = Remembered::new();
    let claiming = Claiming { key: KeyId::new([1; 16]), nonce: Nonce::new([2; 16]), until: 2_000, now: 1_000, most: 4 };
    assert_eq!(pollster::block_on(store.claim(claiming)).unwrap(), Claimed::Fresh);
    assert_eq!(pollster::block_on(store.claim(claiming)).unwrap(), Claimed::Replay);
    assert_eq!(pollster::block_on(store.release(claiming)).unwrap(), Released::Done);
    assert_eq!(pollster::block_on(store.claim(claiming)).unwrap(), Claimed::Fresh);
}
