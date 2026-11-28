---
number: "0283"
title: "A Cron tick polls a window of the watched sites and a wake-up hands due builds to the object of their handle"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

## 0283 A Cron tick polls a window of the watched sites and a wake-up hands due builds to the object of their handle

Built (2026-11-28), B3 of `docs/hosted.md`. The Worker has two more entry points, `scheduled` and
`queue`, both over the one `Control` the API already uses.

- **One queue.** A push webhook (`/v1/hooks`), the poll and an upload all queue through `Control`
  over the Worker's ports, so they are the same rows in D1 and the same wake-up (0132). Nothing
  queues beside it.
- **The tick.** `wrangler.toml` has `crons = ["* * * * *"]`. A tick builds a `Watch` over
  `watch_worker::Smart` (the reference list over `fetch`, no objects) and runs one `step` on a
  `Window` of the watched sites: `WATCH_SITES` (50) of them, from `minute * WATCH_SITES`, wrapping.
  A Worker has a subrequest budget per invocation and no memory between ticks, so the window is
  the cap and the moving start is the fairness. A site that moved queues a build with the trigger
  `poll`, deduped by site and commit, as in the self-host. `Watch::with_window` is the only change
  to the watch crate; its other callers poll everything as before.
- **The drain.** After the poll, and on every wake-up from the queue, `Wake::drain` takes up to
  `BUILD_BATCH` (20) deliveries with `Control::receive` (0280), leased for the wall time of a build
  plus a minute. A message on Queues carries no information, so a lost one costs at most a minute:
  the next tick drains anyway.
- **The hand-out.** Each delivery goes to the build object named by the handle (`POST /start`,
  0281), which answers what it did. `Accepted` and `Again` are done with. `Busy` and `Waiting`
  release the delivery for the time the object says, between a second and ten minutes
  (`Control::defer`), so the object is not asked again before it can say yes. A build that ended,
  ran out of attempts or counts none goes to `Control::give_back`, which settles it. The consumer
  never awaits a build: the object works it from its alarm.
- **Failure is loud.** A tick or wake-up that fails logs the error and, for the queue, retries the
  batch (`max_retries = 5`); `scheduled` logs and the next tick runs again.
- **Known limit.** The queue counts an attempt at each hand-out, and a release keeps the count, so
  a build held back behind a long build of the same handle can use its three attempts waiting. A
  release that does not count needs a change to the queue port; the wait is bounded by the running
  build's lease (two minutes), so it needs a build that runs for more than six.
- **Not tested here.** The two entry points need Cron and Queues, which workerd does not run in
  `wrangler dev --local` for a deploy-shaped test; the window and the settings are tested natively
  and the handlers compile for wasm. The first deploy shows them in `wrangler tail`
  (`docs/hosted-deploy.md`).
