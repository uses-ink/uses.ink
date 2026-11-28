---
number: "0300"
title: "A running build is read from a registry by a tail route, and the dashboard refreshes instead of streaming"
status: built
date: 2026-11-28
area: selfhost
supersedes: []
---

## 0300 A running build is read from a registry by a tail route, and the dashboard refreshes instead of streaming

Built (2026-11-28). The build page said a running build had no log yet, because the control plane stores a
build's events when the build ends. Now `ink serve` keeps what each running build has said, in memory, and three
readers show it: the dashboard's build page, `ink logs` and `ink status`.

**The registry.** `build::Runs` holds, for the last `--live-builds` builds (default 16), up to `--live-events`
typed events each (default 5000, `0` is refused by name). `build::Watched` wraps the worker's builder and tees
every event into it, so the builder, the events and the stored log are unchanged. When a build ends its events
stay until newer builds push it out; events past the limit are counted, not kept, and the reader is told how many
were cut. `Published` is added by the control plane after the builder, so a live position and a stored position
name the same event.

**The route.** `GET /v1/sites/{site}/builds/{build}/tail/{from}` answers `{events, next, open, cut}`: the events
from position `from`, the position to ask from next, whether the build can still say more. It reads the stored
log when the job ended, the registry when it runs, and says `open` with nothing when the build is queued or the
server restarted and holds nothing. It needs the read right on the site, like the build list. A client that asks
again with `next` sees every event once.

**SSE is not used.** The dashboard answers with ordinary pages, and the CSP already allows `connect-src 'self'`, so
an `EventSource` was possible. It is not worth it: the page would need a script (the dashboard's only script is
the passkey one), a stream that outlives a deploy of the server, and a second way to render a line. The build
page is the stored log's page with the events so far, and it asks again every three seconds with a meta refresh
while the job has not ended. It works with no script, in a text browser and behind a proxy that buffers. The cost
is up to three seconds of delay, which a build that takes minutes does not notice.

**The terminal.** `ink logs [BUILD]` prints one line for each event on stdout (the result), follows a running
build with a one second poll up to `--wait` seconds, and with `--json` prints `uses.logs/v1` when it stops.
`ink watch` and `ink push` print the events on stderr as they come, and `ink status` shows the last event of a
running build. The lines come from one renderer on the output layer: the event's name in the colour of what it
means, its facts dim after it.

Why a tail route and not the dashboard's own view of the registry: the dashboard of a self-host reads the control
plane directly, but the CLI is a client of the API, and one route serves both with the same rights.
