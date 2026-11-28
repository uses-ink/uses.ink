---
number: "0280"
title: "A queue delivery is received and finished apart, so the build handle can route it to its object"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

## 0280 A queue delivery is received and finished apart, so the build handle can route it to its object

Built (2026-11-28), B1 of `docs/hosted.md`. `Control::work` takes a delivery, runs the build and settles the
delivery in one call. A hosted build runs in a container under a Durable Object per handle (0281), so the
queue consumer has to read the delivery, hand it to the object and settle it later or not at all.

- **`Control::receive`** takes the next delivery and returns `Received`: the delivery, the build it names and
  its `Routed` handle, with the lease the queue gave it. It runs nothing.
- **`Control::work_delivery`** runs a received delivery and settles it as `work` did; `work` is now
  `receive` then `work_delivery`, so the self-host is unchanged.
- **`Control::give_back`** returns a delivery the object refused (a build already running for the handle,
  or a delivery past the attempt bound) to the queue after the retry delay, without counting a failed
  attempt of the build.
- **One retry source.** The delivery's attempt count is the only one. The object's machine refuses an
  attempt past `Control::ATTEMPTS` and plans its backoff from the same number, so two layers never
  multiply.

Reversal: fold the three back into `work`; nothing else reads them.
