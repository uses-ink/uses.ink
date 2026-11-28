---
number: "0272"
title: "The Worker publishes uploaded built folders directly and refuses source folders with a named diagnostic"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

# The Worker publishes uploaded built folders directly and refuses source folders with a named diagnostic

## Decision

`ink push` works against the Worker for a folder that `ink build -o` wrote. The upload routes were already in the API (`POST /v1/sites/<id>/source` probes a tree, `PUT` sends the missing blobs through the multipart gateway over R2); what was missing is the one thing that works the queue. After a probe answers `201` the Worker runs `Builds::pass` under `wait_until`: up to eight requests taken off the D1 queue, each built by `Direct`, the answer to the client unchanged.

`Direct` is a `build::Build` over the tenant's blobs. A tree that holds `.ink-manifest.json` is a built site: the manifest is read as the intake of a deploy reads one, every file it lists must be in the tree with the listed hash, and the deploy is recorded without copying a byte, since the blobs are already in the tenant's store under their hashes. This is what `ink serve` does for an upload, minus the engine.

A tree without a manifest is a source folder. The Worker cannot run the engine (it loads native plugins), so the build is refused with the diagnostic `worker.build.pending` and the push fails by that name. `POST /v1/sites/<id>/builds` (a build from git) answers 501 with the same code. The fix text says to push the folder `ink build` wrote, or to build on a self-host.

`Calls::read` checks a chunk against the budget before it keeps it, so a request with no length or a wrong one holds at most the limit and is cut where it crosses it.

## Numbers

In the workerd test `ink push` of a built folder finished in 169 ms and the site was served 11 ms later.

## Not done

- Building source folders on the Worker: it needs the engine compiled for wasm or a build container, neither is here.
- The cut-off is covered by the unit-sized limits of the existing 413 tests, not by a chunked request through workerd.
- `wait_until` gives a build the rest of the request's budget. A tree too large to publish in it stays queued; the queue's lease returns it for the next pass, and nothing yet triggers that pass except another upload.
