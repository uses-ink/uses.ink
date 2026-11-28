# Farm failures: what failed in a day of runs, and why

This is the classification of the farm's failed jobs over 15 hours of one working day, with what
was fixed in this repo and what is left. The farm itself is described in `docs/workflow.md` and decision 0047.

## How it was counted

Every job leaves a folder on its host (`~/farm/jobs/<id>/` holds `cmd`, `rc`, `started` and `log`).
The counts below read those folders on the four farm hosts and on `here`, for jobs started in the
last 15 hours, and put each failed job in the first cause its log matches. A job counts as failed
when its exit code is not 0, so cancelled jobs (143) and jobs with no exit code yet are in the
failure rate. They are listed apart. The jobs are every agent's, targeted inner runs included
(`farm cargo clippy -p x`, `farm cargo nextest run -p y`), not only `farm check`.

| Host | Jobs | Passed | Failed | Rate |
| --- | --- | --- | --- | --- |
| petal | 553 | 289 | 264 | 48% |
| farm-a | 536 | 303 | 233 | 43% |
| farm-b | 478 | 284 | 194 | 41% |
| am3 | 511 | 366 | 145 | 28% |
| here | 118 | 100 | 18 | 15% |

The rate runs higher than the 15 hour figure first reported (47, 34, 34, 31 and 13 percent)
because this count was taken later in the day, with more of the failing runs in it.

## What the failures are

| Cause | Jobs | What it is |
| --- | --- | --- |
| Code under development | 322 | A compile error, a clippy or rustfmt finding, or an unused item, in a tree an agent was still editing. The farm worked as it should. |
| Test assertions | 204 | A test failed on its own. Most are goldens (`pages_match_their_goldens`, the `help` pages) and layout counts that another agent's change moved. |
| A gate check | 78 | `cargo xtask check docs` or `layout` reported a problem in the prose or layout of the tree. |
| Other | 72 | Mostly a wrong command line (`--detach` given to `farm cargo`, a package that does not exist), a generator error, or a worker run that hung or failed on its own. |
| Cancelled | 50 | The farm stopped the job because a sibling stage of `farm check` failed first (exit 143). Not a failure of the job. |
| Test timeouts | 39 | The `ci` profile ended a test at its ceiling. 70 `TIMEOUT` lines in 41 jobs in all, 44 of them at the 5 s ceiling. |
| Unfinished | 37 | The job was still running, or its host lost it, when counted. |
| Port in use | 26 | `wrangler dev` could not listen: 25 on the fixed port 8733 of an older `cargo xtask worker`, held by a `wrangler` that an earlier job left running. |
| `Cargo.lock` | 21 | `--locked` refused: the lock file at `main` had two `jiff` entries a dependent named without a version. |
| `worker-build` install | 5 | `cargo install worker-build` exit 101 on `petal`, which has no OpenSSL headers. |

No job failed for lack of memory or disk space, and no log shows an ssh connection that dropped.
The 37 unfinished jobs and the 9 to 19 cancelled ones per host are the only losses the transport
could account for.

Only the last six causes are about the farm and the repo's tests, and those are what this change
addresses. The first four are the gate doing its work.

## What was fixed

- **`Cargo.lock`.** `main` carried a lock file that `cargo metadata --locked` rewrote, so every
  `--locked` command, `farm bless` and `cargo nextest run --locked` included, failed on every host
  with exit 101 until the lock was regenerated. The two `jiff` entries now name their version.
- **Leftover processes holding ports.** `cargo xtask worker` starts `wrangler dev` in a process group
  of its own, so that dropping the session stops wrangler and the `workerd` under it with one
  signal. The farm stops a job by signalling the job's groups, which does not reach that one, and
  a destructor does not run when `xtask` is killed. Every job that timed out or was cancelled
  during a worker run left a server behind: wrangler trees (9 processes on `farm-a`, 4 on `farm-b`) were still running hours later,
  and the one on port 8733 failed about 25 later runs. The ports are already free ones asked of the
  kernel (`Case::port`); the leak remained. Two changes close it:
  - `tools/xtask/src/worker/serve/guard.rs` starts a watcher shell that holds the read end of a pipe
    `xtask` owns. When `xtask` ends for any reason the kernel closes the pipe and the watcher stops
    wrangler's group. It waits for an event; nothing polls. It has a test.
  - the farm's job body (`tools/farm/src/host/transport/program.rs`) tags the job's command with
    `FARM_JOB=<job folder>` and, when the job ends or is stopped, kills every process that carries the
    tag, whatever group or session it moved to. A test starts a process under `setsid` and
    checks it is gone. This also covers `chromium` from `cargo xtask shoot` and any other tool.
- **Timeouts at the `ci` ceiling.** Under the `ci` profile a test that normally takes tens of
  milliseconds was ended at 5 s 44 times in 26 jobs. The likely cause is the hosts' shared disks, where a
  test that syncs many files stalls (not reproduced on a quiet machine). `reads_a_deploy_of_more_than_a_hundred_files`
  (130 blobs, each synced and renamed by the directory store, 10 of the 44 times) is the clearest case; the
  deep tree of `host-native`'s `git` test (6 000 nested folders written object by object) is the other. There is
  nothing to wait on in them, so they were not made event driven. `.config/nextest.toml` now gives
  the edge Worker's `serve` binary the 60 s hang ceiling the other file heavy binaries have, and
  every other test 20 s instead of 5. The ceiling is for a hang; the 100 ms budgets are checked
  on a quiet machine, as before.
- **Goldens.** 195 of 481 goldens had a header from before the harness wrote the form it writes
  now (`source` as a crate-relative path, `input_file` the same, an `assertion_line`). The
  fixture harness writes a golden whose body is right again under `INSTA_UPDATE=always`, which is
  what `farm bless` sets, so one `farm bless` refreshed every header and `jj diff` shows only header lines
  changed. The two goldens of tests that call `insta` directly, which the harness does not own,
  were edited by hand to the same form. `cargo xtask check lint` (the layout rules) now fails, naming
  the golden, on a header with a key the current form does not write, a `source` that is no file,
  or an `input_file` that is not a file beside the golden: a stale or orphaned golden. The harness
  keeps its own failure for a golden with no case (`Orphan`) at test time.

## What remains

- **`petal` cannot build `worker-build`.** It has no `openssl-devel` and `pkg-config` package, so the
  `cargo install worker-build` of `cargo xtask worker` fails there with exit 101 (5 runs). That is the host,
  not the repo. Install the packages, or keep `farm check worker` off `petal` with `--host`.
- **`cargo xtask worker` downloads at run time.** `worker-build` fetches esbuild and `npm ci` the
  packages, so a slow network ends a run at the limit (exit 124, seen on `farm-b`).
- **Two test files start wrangler themselves.** `crates/surface/cli/tests/hosted.rs` and
  `hosted_builds.rs` also use `process_group(0)` for a `wrangler dev` and have no watcher. The farm's
  tag now covers a job that runs them; running them by hand does not.
- **Leftover processes already there.** The wrangler trees that were left before these changes are
  still running on `farm-a` and `farm-b`. Nothing cleans them: a person has to stop them on the host,
  for example with `pkill -f 'target/hosted/node'`.
- **File heavy tests stall on shared disks.** The ceiling is raised; the tests are as slow as before. A
  scratch folder on a memory backed file system for the farm's hosts would remove the cause.
- **Cancelled jobs count as failures** in the rate. A `farm check` that stops its other stages on
  the first failure shows one failure and up to five cancellations.

## The installed `farm` against the checkout

`farm --version` on this machine reports source hash `215a94749ebaf063`. The checkout's
`tools/farm` hashes to `7fd826abd48eba74` (the digest `build.rs` computes), which is the tree of
the last commit that touched it, the fix that stops a cancelled call from waiting for processes that
outlive its child. The installed hash matches none of the four latest commits of `tools/farm`, so
it was built from a tree that is not on `main`. The installed source is not available, so the two
could not be diffed; none of the failures above is a farm bug that the checkout already fixes, except
that a cancelled call used to wait for processes that outlive its child.
The installed binary was not replaced: the tag is part of the script the client sends, so it takes
effect once a farm built from this tree is installed.
