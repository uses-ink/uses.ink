---
number: "0281"
title: "One Durable Object per handle owns the builds as a pure state machine with a lease, a ring and a reaper"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

## 0281 One Durable Object per handle owns the builds as a pure state machine with a lease, a ring and a reaper

Built (2026-11-28), B1 of `docs/hosted.md`; the container side is B2.

- **The machine is a crate with no Worker in it.** `uses-ink-edge-object-build` holds `Machine`, which reads no
  clock: every call carries `now`. It is tested natively with property tests over random sequences (never two
  running builds, a lease that every event renews, an attempt taken once) and a lifecycle suite.
- **Never two builds at once per handle.** `start` refuses a second build with `Refused::Busy`; a delivery of
  the running build is `Again`, so a redelivery after eviction does not start it twice.
- **Lease and wall.** Each event renews the lease (default 2 min); an attempt is also bounded by a wall time
  (15 min). `reap` ends a build past either, as `Crashed` with a diagnosable row: build, attempt, last event
  and the time it went quiet. Limits are `Limits`, built from settings and checked (`LimitError`).
- **Retries.** At most `Control::ATTEMPTS` attempts, from the delivery's own count (0280); the backoff doubles
  from 30 s to a 10 min cap.
- **The live log is the typed event stream.** `Ring` keeps the last 4096 `build::Event`s, each with a
  monotonic sequence number; `read(cursor)` returns a page of at most 256 and the next cursor, or
  `Truncated { asked, oldest }` when the cursor fell off the ring. The ring is memory only: the stored log
  (0079) is the durable one, written by the finish. The `Row` of the machine is persisted in the object's
  storage, so a restart keeps the state and loses only the ring.
- **The Worker shell.** `BuildObject` in `uses-ink-edge-app` starts the build from an alarm (`Pending` records
  that it began, so an evicted object does not begin it twice), serves `GET /v1/builds/{id}/log` pages with
  `ink-log-next` and `ink-log-ended` headers, and cancels. The API authorizes the route (`Call::Live`: read on
  the build's own site; `202` while it runs, the stored log when it ended) and the client follows by cursor.
- **Reversal.** The log could stream over a WebSocket; the cursor read is kept because it needs no state in
  the object per client.
