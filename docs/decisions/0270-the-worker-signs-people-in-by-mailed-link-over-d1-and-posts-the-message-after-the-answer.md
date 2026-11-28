---
number: "0270"
title: "The Worker signs people in by mailed link over D1 and posts the message after the answer"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

## 0270 The Worker signs people in by mailed link over D1 and posts the message after the answer

Built (2026-11-28), the sign-in part of W2 of `docs/hosted.md`, over 0066 (the link and its sessions), 0134
(the mail adapter), 0200 and 0201 (the Worker).

- **The door is the self-host's door.** `edge-api`'s `Door` already built for wasm (the passkey spike put the
  entropy features on `getrandom`, `uuid` and the clock's draw under it), so nothing was split: it runs on the
  Worker as it runs in `ink serve`, over the same `control::signin::SignIn` rows in D1. `Hosting::wire` puts it
  beside `Api` and `Hooks` (`Routed`), so `/v1/login`, `/v1/session`, `/v1/sessions` and `/v1/approve` are
  answered, with the single-use link, its 15 minutes, the sliding session (7 days idle, 30 at most), revoke
  and list, the Origin check, the step-up window and the one answer for every address. `Pending::SignIn` is
  gone; the page a link opens (`/login/<token>`) is the dashboard's, so it answers `worker.route.pending` with
  the rest of the dashboard.
- **The door's settings are variables, parsed once.** `Entering` reads them into typed values, each unusable
  one a `Unready` that names it: `LOGIN_BASE` (the API host's `/login`), `LOGIN_TTL`, `SESSION_EXPIRY`
  (`sliding` or `absolute`), `SESSION_IDLE`, `SESSION_LIMIT`, `SIGNUP` (`open` by default here, where the
  self-host's is `first`: a hosted product takes anyone who proves an address), `RATE_ADDRESS` and
  `RATE_SOURCE` (as `5/1h`), `RATE_TRACKED`, `OUTBOX`, `LOGIN_GET`, `ALLOW_ORIGIN` (comma apart), `STEP_UP`.
  The cookie is `__Host-ink-session`, `Secure`, `HttpOnly`, `SameSite=Lax` when `ORIGIN` is `https`; plain `http`
  is taken for a local name only, and any other is `Exposed` and the Worker does not start.
- **The mail is the `Cf` adapter over one transport.** The provider is still the owner's (HQ9), so the Worker has
  `Relay`: one JSON message a call (`from`, `to`, `subject`, `text`) posted by `fetch` to `MAIL_URL`, with
  `MAIL_TOKEN` as a bearer credential when it is set. `MAIL_URL` and `MAIL_FROM` are required, so a Worker that
  could take an address and send nothing does not start. Its error holds neither the message nor the
  address. The door fills an in-memory `Outbox`; the app hands the courier's `step` to `waitUntil` after the
  answer is sent, so the answer does not wait for the provider, and `Telling` writes what happened to the log
  without an address or a link. A message the relay refused is not sent again (the courier's rule, 0066): the
  person asks again.
- **Tested through workerd with the real transport.** The e2e test (`cargo xtask worker app`) runs a relay of
  its own that checks the bearer token and keeps what it is given, as `mail::Capture` does natively: the link
  is asked, the message arrives with `from`, `to`, a subject and the link, looking at the link does not spend
  it, redeeming it sets the cookie and makes the account, a second redeem is `404`, a request with no origin
  or another one is `403 auth.origin.refused` and sends nothing, a second sign-in lists two sessions with one
  `current` and revokes the first by id, the fifth ask of an hour under `RATE_ADDRESS=4/1h` is `429` with
  `Retry-After`, and ending the session clears the cookie. Native tests in `edge/worker/tests/api.rs` run the
  same routes over SQLite with the `Capture` outbox and pin the variables' refusals.

**Numbers** (farm-a, workerd through `wrangler dev --local`): the Worker is `index_bg.wasm` 4531409 bytes raw
(+349 KB over 0201), 1308100 gzip; `wrangler deploy --dry-run` uploads 4481.12 KiB, 1302.91 KiB gzip. A link
is asked in 11 ms and the relay has the message 112 ms after the ask; a link is redeemed in 19 ms.

**Not done:** the limits of asking for a link (per address, per source) are counted in the isolate's memory, as
the self-host's are in its process, so two isolates count apart: a limit shared by all of them wants a row or an
object, and is the next change to this door. The outbox is the isolate's too: a message is lost when the
isolate is evicted between the answer and the post, which `waitUntil` makes a matter of seconds; the link is
asked for again. The `worker.route.pending` fix text in the catalog still lists sign-in as planned.
**Reversal:** a relay that takes another shape is another `Transport`; the door's limits in rows replace the
limiter without a change to its routes.
