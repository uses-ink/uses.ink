---
number: "0274"
title: "The dashboard is not served by the Worker yet, because of where its pages and its glue live"
status: proposed
date: 2026-11-28
area: hosting
supersedes: []
---

# The dashboard is not served by the Worker yet, because of where its pages and its glue live

## Decision

The Worker keeps answering every page outside `/v1` with `501` and the code `worker.route.pending` (0201). Serving the dashboard from it needs two moves that touch work in flight on the dashboard, so this decision records what was measured and what the moves are, and leaves the moves to be made when that work lands.

## What was measured

- **The pages compile for the Worker.** `cargo check --target wasm32-unknown-unknown -p uses-ink-edge-app -p uses-ink-web` passes. On its own, `uses-ink-web` fails to build for that target on the `getrandom` crate, which needs its `js` feature there; `uses-ink-edge-api` turns it on, so any build that holds the API has it. `web` depends on `build`, `config`, `control`, `diag`, `engine`, `model`, `token` and `freehand`, none of which reach for a socket, a thread or a file.
- **The layers forbid the Worker to take it.** `uses-ink-web` is in `crates/surface/web`, and the Worker is `crates/server/edge`. A crate depends on its own layer or an earlier one, and `server` is earlier than `surface`, so the `layer` rule of `cargo xtask layout` refuses the edge. Every dependency of `web` is of the `core`, `port` or `server` layer, or of the open `standalone` one, so the crate could sit under `crates/server` and the cli, which is later, would still depend on it.
- **The glue is not in `web`.** The `Screens` implementation (`Browser`), the cookie and form handling, the Origin check, the asset route and the CSP are in `crates/surface/cli/src/selfhost/dash` (about 1400 lines). They are written over `Answers`, so they call the API as the browser that asked, which is what a Worker needs too. They are bound to the self-host's `Control<Ports>`, its `Chosen` resolver and its `Repos<Wire>`.

## The moves

1. Planned: `web` moves to `crates/server/web`, or the glue gets a crate in the `server` layer that takes `web` as a dependency of its own layer.
2. The glue (`Hosted`, `Pages`, `Browser`) moves out of the cli into that layer and is made generic over the control plane's ports, the resolver and the repository reach. The Worker passes its D1/R2 ports, the DNS-over-HTTPS resolver of 0275 and no repository reach until forges are on.

Then `Pending::Dashboard` goes, the Worker routes every page to `Hosted`, and the asset route and the CSP are the self-host's.

## Why not now

Both moves rewrite paths and signatures of files that the dashboard work (the approval page of 0262, the dashboard's data, its looks) is changing at the same time. A move done under it leaves the other work a conflict in every file. The numbers a move needs, the size of the Worker with `web` linked and the latency of a page, can only be measured after it.

## Not done

- Everything above. The sign-in link, the approval of keys and the sites are served as JSON by the API (0270, 0271), and the page that the link in the mail opens is the dashboard's.
