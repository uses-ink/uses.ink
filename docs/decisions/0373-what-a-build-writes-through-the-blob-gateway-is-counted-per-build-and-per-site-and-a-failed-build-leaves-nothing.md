---
number: "0373"
title: "What a build writes through the blob gateway is counted per build and per site, and a failed build leaves nothing"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

## 0373 What a build writes through the blob gateway is counted per build and per site, and a failed build leaves nothing

Built (2026-11-28). The gateway of 0282 stored whatever a builder PUT, up to 64 MiB a blob, under the site's tenant. Nothing
capped how much a build or a site wrote, and nothing said that the blobs of a build that failed were ever collected: a blob
the store held was not queued by 0150, since no row named it, so a builder in a loop could fill the bucket.

- **The caps.** `Allowance` (`uses-ink-build`): `BUILD_WRITE_BYTES` for one build (512 MiB), `TENANT_WRITE_BYTES` for one site
  over `TENANT_WRITE_WINDOW` seconds (2 GiB, one day, at most seven), read by `Settings` with the other build variables.
  A zero cap or a window past seven days is `Unset::Allowance`, not a default.
- **A ledger, not counters.** `gateway_write` (migration 331, typed builders only): a row for each blob a build wrote, with
  the build, the site, the bytes and the time, keyed by build and blob. The counters are sums over it (the build's, and the
  site's since the window began), so no second number can drift from the rows. `Control::reap` forgets rows older than the
  longest window, and a site's removal deletes its rows. The port is `build::Writes`, which `Control` implements.
- **Cut off before the write completes.** The egress handler asks `Gateway::room` for a PUT: the tighter of the blob limit and
  what the build and its site have left. `bounded` counts the body as it arrives and stops at that, so the Worker never holds
  a body it would not store. Then `Gate::admit` records the blob and the store takes it. Reads (`GET`, `HEAD`) ask nothing.
- **Atomic.** The check and the row are one conditional `INSERT ... SELECT ... WHERE`: both sums plus the new bytes must be
  within their caps, so two writes at once cannot both pass. A repeat of the same blob by the same build replaces its row.
  The sums include a row about to be replaced, which is conservative. Bytes are counted when the blob is admitted, whether
  or not the store then fails or the hash mismatches: the builder sent them.
- **The refusal is typed.** `build.gateway.quota` (catalog): `413` when the build's cap is the one passed, a retry of the
  same build meets it again, and `429` when the site's window is, which a later retry may not. The body carries the reason,
  the numbers and the fix naming the setting. The event `gateway-quota` is in the build's log, told to the build object as the
  forge refusals of 0372 are, in the live log at once and in the settled log before the builder's last event.
- **Pending, then collected.** A blob the store lacked (`fresh`) is queued in `doomed` in the same batch as its row, with the
  time of the write. 0150's collector deletes it after the grace unless a deploy or a preview of the site names it, and a
  deploy that does takes it off the queue when it is recorded. So a failed or abandoned build leaves nothing after
  `--blob-grace` (900 seconds by default, longer than a build's wall), and a published build's blobs stay. A blob the store
  already held is counted but not queued: it may belong to another deploy, or to a bundle that is waiting to be built.
- **Tests.** `crates/server/control/tests/control/writes.rs` runs the ledger over SQLite and a directory: the sums, a write
  past the build's cap and past the site's window (refused, nothing stored, nothing recorded), the window passing, a failed
  build's blob gone after the grace while a published build's stays, a held blob not queued, a removed site's rows gone and
  old rows forgotten. `crates/port/build/container/tests/quota.rs` runs the gateway over a recording ledger: a build that writes
  past its cap is cut off with `413` and stores nothing, a site past its window gets `429`, the room is the blob limit until a
  cap is tighter, and a held blob is recorded as held. `crates/server/edge/worker/tests/builds.rs` covers the settings.

**Left.**

- **A crash between the batch and the store** leaves a pending row for a blob that was not stored: the collector deletes nothing
  and dequeues it, so nothing leaks. A crash after the store and before the batch cannot happen: the batch is first.
- **The race with a slow publish** is 0150's: a build whose upload and deploy are further apart than the grace can lose a blob.
- **Bytes of a body that is cut off are not counted**, since they were never stored; a builder can make the Worker read up to
  the room left each time. The wall time of a build bounds how often.
- **A bundle's blobs are the API's, not the gateway's**: an upload through the API is capped by its own limits (0201), not these.
