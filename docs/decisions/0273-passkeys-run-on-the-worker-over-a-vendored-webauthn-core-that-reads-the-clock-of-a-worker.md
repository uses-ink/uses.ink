---
number: "0273"
title: "Passkeys run on the Worker over a vendored webauthn core that reads the clock of a Worker"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

# Passkeys run on the Worker over a vendored webauthn core that reads the clock of a Worker

## Decision

The passkey routes (`/v1/passkeys/...` and the recovery codes) answer on the Worker through the same `Ceremonies` the self-host runs, over D1. `Hosting::wire` builds them from `Entering`: the relying party is `RP_ID` (the API host without its port when it is not set) and `RP_ORIGIN` (the API's own origin when it is not set), the ceremony cookie sits beside the session cookie, and `CHALLENGE_LIMIT` and `RECOVERY_LIMIT` (as `5/1h`) set the per-source rates. A relying party that cannot work is a typed `Unready` naming the variable. `Pending::Passkeys` is gone, and the catalog's fix text no longer lists sign-in or passkeys as planned.

`webauthn-rs-core` 0.6.2 reads the clock with `SystemTime::now()`, which panics on `wasm32-unknown-unknown`, so a registration traps in a Worker (0096). The copy that the spike proved is now in the tree at `vendor/webauthn-rs-core` and the workspace takes it by `[patch.crates-io]`. It differs from the published crate in three files: `Clock` in `src/interface.rs` (`Date.now()` on that target, `SystemTime::now()` elsewhere, with a target-specific `js-sys` dependency in `Cargo.toml`), a line in `src/lib.rs`, and `core.rs` named `ceremony.rs`. The crate is MPL-2.0, a file-level licence, so the modified files stay under it: its text is `vendor/webauthn-rs-core/LICENSE`, the README says what changed, and `deny.toml` already allows the licence for this crate. `vendor` is excluded from the workspace, so its code is not linted as ours, and the layout rules treat it as foreign code like `spikes`. The patch is dropped when upstream reads the clock the same way.

## Test

The workerd end-to-end test registers a passkey for the person who signed in by mail with a software authenticator (attestation `none`, ES256), refuses a registration that claims another origin, lists the passkey with no key material, signs in with it in a fresh browser (the session is a cookie only), and refuses a tampered signature. The registration is the step that trapped before the patch.

## Not done

- The page that carries the dashboard's one script (`passkey.js`) is the dashboard's (0274); the API routes it calls are here.
- The limits of challenges and recoveries are per isolate, as in 0270.
