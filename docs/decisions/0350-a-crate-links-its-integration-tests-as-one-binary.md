---
number: "0350"
title: "A crate links its integration tests as one binary"
status: built
date: 2026-11-28
area: build
supersedes: []
---

## 0350 A crate links its integration tests as one binary

Built (2026-11-28). Cargo makes every file in `tests/` a binary of its own, and each binary is a link of the crate and
every dev-dependency. For `uses-ink-cli` that was 29 links of a tree that holds wasmtime, cranelift, gix and rustls; in
a cold build they were most of the crate's time, and after an edit to any crate under the CLI every one of them linked
again (the numbers are in `docs/build-speed.md`).

- **One binary per crate: `tests/all.rs`.** It names every test file as a module, so the files stay where they are and
  every path that cites them (`crates/surface/cli/tests/serve.rs`) still holds. `autotests = false` in the crate's
  `Cargo.toml` turns off the discovery that would build each file twice, and a `[[test]]` names the one target.
- **Nothing is silent.** With discovery off a new file nobody listed would never run, so `every_test_file_is_listed`, a
  test of the binary itself, fails when a `tests/*.rs` file is not a `mod` of `all.rs`.
- **Isolation stays.** nextest runs each test in a process of its own, so statics, ports and the working directory are
  as private as before. What changed is the name: a test is `selfhost::the_loop`, not `selfhost` plus `the_loop` under
  its own binary. `.config/nextest.toml` selects by `package(...) & test(/^selfhost::/)` where it selected
  `binary_id(...::selfhost)`.
- **Shared helpers are modules of the root** (`mod rig;`) and a file takes them with `use crate::rig;`. A crate
  dependency a test file names with `extern crate x as y;` is declared once, in `all.rs`.
- **Scope.** Taken for `uses-ink-cli`, `uses-ink-edge-api` and `uses-ink-host-native`, the three crates with six or more
  test files. A crate with one to four small test files keeps them: the saving there is under the 5% the measurement
  set as the floor.
