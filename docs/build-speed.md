# Build speed

How long the loop takes and where the time goes: what was measured on the farm, what changed
because of it, and how to measure again. The workflow itself is `docs/workflow.md`; the
convention that came out of it is decision 0350.

All numbers are from the farm, never from a laptop. Unless a row says otherwise the host is
`petal` (8 cores, one slot) with `CARGO_BUILD_JOBS=8`, mold as the linker and
`debug = "line-tables-only"` (what `farm` sets). The other agents share these hosts, so each row
gives the load average when it ran and, where it matters, CPU seconds (user plus system), which
move less with load than wall time does. Treat a difference under 10% as noise.

## What was measured

### A cold build

`cargo test --workspace --no-run --timings` in an empty `target/` on `farm-a` (16 cores, 8 jobs,
load about 19 from other jobs, so every unit ran slower than it would alone):

| Step | Wall | Unit CPU seconds |
| --- | --- | --- |
| Cold test build of the workspace | 1126 s | 8892 |
| Then `cargo clippy --workspace --all-targets` | 211 s | not taken |

Where the 8892 went:

| Share | CPU seconds | What |
| --- | --- | --- |
| 40% | 3525 | dependencies, built at `opt-level = 3` in the dev profile (decision in `docs/conventions.md`, Tests) |
| 60% | 5367 | our crates |
| 16% | 1385 | `uses-ink-cli` alone: its library, the `ink` binary and 29 test binaries |
| 6% | 550 | `cranelift-codegen` (one unit) |
| 5% | 499 | `uses-ink-edge-api`: library plus 7 test binaries |
| 5% | 414 | `uses-ink-host-wasmtime` |

Each integration test binary of the CLI took 10 to 68 s in that build and nothing in it is big: they
are 50 to 500 lines. The time is the link. A test binary is the crate's library and every
dev-dependency (wasmtime, cranelift, gix, rustls, proptest), so every file under `tests/` is a link
of a large tree. That is the finding the change below acts on.

### The edit loop

Warm `target/`, one file touched, then the command. Rows marked "same" were not touched by a change
and are the baseline the others are measured against.

| Case | Before | After | Load |
| --- | --- | --- | --- |
| touch `uses-ink-cli` lib, `nextest run -p uses-ink-cli --no-run` | 16.3 s (18 CPU s) | 6.2 s (7.5 CPU s) | 12 / 8 |
| touch `uses-ink-model`, same command | 19.6 s (27.7 CPU s) | 8.9 s (17.2 CPU s) | 17 / 8 |
| first test build of the CLI after a fresh copy of `target/` | 45.0 s (142 CPU s) | 34.7 s (113 CPU s) | 7 / 8 |
| touch `uses-ink-model`, `check -p uses-ink-cli` | 4.5 s | same | 15 |
| touch `uses-ink-cli` lib, `check -p uses-ink-cli` | 1.7 s | same | 14 |
| touch `uses-ink-model`, `clippy -p uses-ink-cli --all-targets` | 7.4 s | same | 13 |
| touch `uses-ink-engine`, `check -p uses-ink-engine` | 1.2 s | same | 13 |
| touch `uses-ink-engine`, `nextest run -p uses-ink-engine --no-run` | 3.4 s | same | 12 |
| touch `uses-ink-token`, `check --workspace --all-targets` (90 units) | 18.8 s | same | 10 |
| nothing touched, `check --workspace --all-targets` | 0.6 s | same | 10 |

A leaf check is a second or two and a core check is a handful of seconds: the check loop was never
the problem. The test build was, and it scaled with the number of test binaries.

### The test run

Nextest in the `ci` profile as `farm` runs it (4 test threads), `petal`:

| Case | Before | After |
| --- | --- | --- |
| `nextest run -p uses-ink-cli`, wall | 49.6 s | 29.1 s |
| same, sum of the tests' own seconds | 281 s | 156 s |
| `nextest run --workspace`, wall | 52.8 s | 35.4 s |
| `farm check test` (components, build, run), wall | 221 s | 137 s |

The `before` row of the stage ran 4 tests that fail for reasons that are not this work (three
`uses-ink-web` goldens on the commit it started from, one test that read a database a sibling
workspace had left in the seeded `target/tmp`); the `after` row passed. The stage includes the
build of whatever the seeded `target/` did not have, so the stage number is the coarsest one here.

Where the test seconds went: 25 tests of the CLI took 4 to 22 s each, of 1653 tests, and they were
79% of the suite's summed time. The cause is one line in the rig, not 25 slow tests (see
Changes, third row).

### Per stage of `farm check`

Median passes from `farm status` before this work, by host (mixed load, so a spread and not a
number): lint 20 to 161 s, test 119 to 137 s, docs 8 to 166 s, sites 27 to 97 s, worker 45 to 56 s,
wasm 1 to 22 s. Pieces of `lint` and `docs` measured on `petal` in a warm `target/`:

| Piece | Wall | CPU s |
| --- | --- | --- |
| `cargo fmt --all --check` | 1.9 s | 1.6 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 18.6 s | 91 |
| `cargo deny check` | 1.9 s | 2.4 |
| `cargo xtask layout` | 8.2 s | 10.5 |
| `cargo test --workspace --doc`, first run | 51.1 s | 203 |
| `cargo test --workspace --doc`, warm | 8.2 s | 8.6 |
| `cargo test -p freehand --target wasm32-wasip2` | 2.1 s | 6.3 |
| `farm cargo check -p x`, no-op, client overhead | about 2 s | |

The doc tests are 71 rustdoc runs of which 68 find no doc test; a warm run is 8 s and the cold 51 s
is rebuilding the libraries in the doc-test profile.

### The crate graph

`cargo tree -d` shows 46 crates in two versions. The ones that cost build time:

- `syn` 2 and 3, `thiserror` 1 and 2, `sha2` 0.10 and 0.11, `rand_core` 0.6 and 0.10, `parking_lot`
  0.12 and 0.13: each pair is two builds of a small crate. Dropping one needs a bump upstream.
- `wit-component`, `wit-parser`, `wasm-encoder`, `wasm-metadata` and `wasmparser` in 0.262 and
  0.263: five crates twice. `wasmtime` 51 and `xtask` want 0.263; the `wit-bindgen` macro of the
  guests wants 0.262. They meet when `wit-bindgen` does.
- No light crate pulls a heavy dependency on its own: `sea-query` is `default-features = false`
  with the SQLite backend only, `tokio` is taken by feature, `reqwest` has no TLS feature of its
  own, the one TLS stack is rustls over ring.

## Changes

Each is its own commit, so one can be reverted alone.

| Change | What it buys | Risk |
| --- | --- | --- |
| `Cargo.lock` named a dependency `jiff` where it holds two versions of it, so every cargo run on a host rewrote the lock, and the farm's sync put the old text back. The lock's mtime moved, the `host-image` build script (which has `rerun-if-changed` on `Cargo.lock`) ran again, and so did the 6 crates that depend on it, on every command. | a no-op `check --workspace` rebuilt 7 units each time (2.6 s in cargo) and rebuilds none; `--locked` (CI, xtask) would also have refused the lock | none: the file is what cargo writes |
| `uses-ink-cli` links its 29 integration test files as one binary, `tests/all.rs` (decision 0350). | the CLI's test link cost falls from 29 links to 1: -62% wall and -58% CPU on a touch of its library, -55% on a touch of a core crate, 20% less CPU for the first build; the cold CLI test units were 10% of the cold build's CPU | low: the files and every path citing them stay; nextest filters select by `package(...) & test(/^name::/)`; a test file nobody listed fails `every_test_file_is_listed`; test names gain a `file::` prefix |
| Same for `uses-ink-edge-api` (7 files) and `uses-ink-host-native` (6 files). | 12 links fewer; not timed on its own, the saving per link is the CLI's | low, same as above |
| The rig's server starts with `--auth-skew 3` and not 10. The server refuses signed calls for as long as the skew after it starts (so a restart cannot replay a call), and every test that signs a call waited that out: 9 s of a 12 s test. | the CLI suite runs in 29 s and not 50 s, its tests' own seconds fall from 281 s to 156 s, and the slowest test from 22 s to 14 s | the margin for a request that is signed and then delayed is 3 s, not 10: host and server share one clock, but a loaded CI runner should be watched for `auth.signature` refusals |
| The rig picks a free port by binding port 0 and letting go of it, so a parallel test or a service of the host could take it before the server bound it; the test then waited its 60 s patience and failed. A start that finds `Address already in use` is tried again on another port, five times at most. | a rare 60 s failure becomes a retry; it showed in the one run where a stale server was left on the host | none: a start that never gets a port still fails, with its own message |
| `cargo xtask worker app` named the CLI's test binaries `hosted` and `hosted_builds`; it names `all` and the filters `hosted::` and `hosted_builds::` now. | the worker stage still finds its two tests (it failed with "no test target" until this was changed) | none |
| CI cancels the stale run of a pull request when a new push arrives (a `concurrency` group); a run on `main` is never cancelled, so the cache it saves is kept. | runner minutes only; no change to the time of one run | none |

## What was left alone, and why

- **`[profile.dev.package."*"] opt-level = 3`** is 40% of a cold build, and cranelift alone is 6%.
  It is also what keeps the 100 ms test budgets and the highlighting budget true (the comment in
  `Cargo.toml` says why 3 and not 2). Lowering it for cranelift would make every component test
  slower than its budget. A cold build is paid once per fresh dependency set; the warm loop does
  not see it. Not changed.
- **`debug = "line-tables-only"`** is set by `farm` and by the user's cargo config, and CI sets debug
  to 0. Putting it in `Cargo.toml` changes no artifact on the farm. Not changed.
- **A linker setting.** `farm` sets mold per host; the repo sets none, so CI links with the
  toolchain's default. A `.cargo/config.toml` entry would break hosts without mold, and measurement
  here has no CI runner to compare. Not changed.
- **`doctest = false` on the 68 crates with no doc test** would take the warm doc-test run from 8 s
  to about 2 s, and would make a doc test added later pass nothing and say nothing. Under the 5%
  line of the gate; not changed.
- **The `uses-ink-cli` library** (330 CPU s of the cold build, about 100 s alone) is the one crate
  that would pay to split, and incremental compilation already makes an edit to it cost a rebuild
  of the changed code only (a touch is 1.7 s in `check`). No split without a case where a real
  edit is slow.
- **The worker stage** runs its three cases one after another, each with a `worker-build`. The npm
  packages and the `worker-build` binary are already cached under `target/hosted` by a stamp and a
  presence check, so nothing is installed twice; the cases could overlap on a host with the cores.
  Not changed: no stage reads from it and CI does not run it.
- **sccache** was not tried: CI has `Swatinem/rust-cache` per stage and the farm has warm,
  reflinked directories, and neither would gain from a second cache layer.
- **Test threads.** `farm` runs nextest with 4 threads per slot so the 100 ms tests keep a quiet
  core. The long tests wait on a server rather than compute, so more threads would shorten the
  suite and put the budgets at risk; the right fix is fewer waits (the skew above), and what is left
  is the 10 s `push` tests, which start with their own `--auth-skew 5` on purpose (decision 0080).
- **Test binaries of the small crates.** A crate with four or fewer test files links four binaries of
  a smaller tree; the saving is under 5% of the suite. Decision 0350 draws the line at six files.

## How to measure again

Everything goes through the farm; pin one host to compare and look at `farm status` for load first.

    farm --host petal --fresh cargo nextest run -p uses-ink-cli          # the log has the build and each test's seconds
    farm --host petal --fresh check test                                 # the stage, wall time in "ran N s"

For a cold build and cargo's own report, run on a host in a scratch copy with its own `target/`
(the report is not copied back by `farm`, so `scp` it):

    ssh farm-a 'mkdir -p ~/bench && rsync -a --exclude target ~/farm/uses.ink/<workspace>/ ~/bench/cold/'
    ssh farm-a 'cd ~/bench/cold && CARGO_BUILD_JOBS=8 cargo test --workspace --no-run --timings'
    scp farm-a:bench/cold/target/cargo-timings/cargo-timing.html .

The page holds a `UNIT_DATA` array (name, mode, start, duration per unit), which is what the tables
above were summed from. For an edit loop, `touch` a file and time `cargo check -p <crate>` twice: the
first run after a change of command line rebuilds features the other command did not build.

For the slowest tests, read the `PASS [ 12.2s ]` lines of a run's log and sort on the number. A
test that takes the same seconds in every file is a wait in shared code: look at the rig before the
test.

A rebuild of everything after a fresh workspace means a fingerprint changed. Run the command twice
on the host; if the second still compiles crates, look at `target/` and at `git status` of
`Cargo.lock` first (that was the lock bug), then at a build script without `rerun-if-changed`.
