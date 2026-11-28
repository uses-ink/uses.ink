---
number: "0251"
title: "The forge hook and self-host review fixes, and the limits they leave"
status: built
date: 2026-11-28
area: security
supersedes: []
---

## 0251 The forge hook and self-host review fixes, and the limits they leave

Built (2026-11-28). Two read-only reviews of the forge hook (0161) and the self-host CLI and dashboard (0210, 0190)
gave a list of findings; each was read against the code, and the real ones were fixed in a commit of their own. The
git reach is 0250. This records what was fixed and what is left, so no limit is silent.

**The forge hook.**

- **A push that cannot be queued does not use up its delivery.** The delivery id is claimed in the nonce store
  before the build is queued, so a queue that failed made the forge's retry a `409 replayed`. A failed queue now
  releases the claim (`Nonces::release`). The hosted store (`edge/worker`, a Durable Object) has no release yet, so
  there the claim is kept until its window ends and the log says `claim-kept`; the default of the port is that
  answer, which is a limit, not a silence. **Reversal:** add `release` to the object's ledger.
- **A missing signature header is answered as a bad one.** A followed repository answered `400 hook.header.missing`
  and an unfollowed one `401 hook.signature.invalid`, which told a stranger which repositories are followed. Both now
  answer `401 hook.signature.invalid` with one message. The forge crates still say `Missing` to their own callers.
- **The forge crate's replay window is empty at each delivery.** Each delivery makes its own forge crate
  value, so the in-crate `Intake` memory never holds an earlier id; the nonce store is the replay memory. The
  window stays in the crate for a caller that keeps one value across deliveries (its tests do), and `remember`
  says so.
- **A proof binds the claim it was read for.** `bind_repo` takes the challenge the proof was read for and refuses
  (`repo.claim.unknown`) a claim that was asked for again since, so a stale read never binds a fresh claim.
- **Left as is.** `claim_repo` reads the site's source with `Repo::at(..).ok()`: a source that is no repository is
  the refusal `RepoSource`, which is the typed outcome, so the parse error has nowhere better to go. The forge
  API client (`Wire`) now refuses an address with no host as `Unwired::Hostless` and no longer as an empty name.

**The CLI and the dashboard.**

- **The first-run link is never hidden.** `-qq` prints it, alone, on stderr; with `--json` the report on stdout carries
  it as `admin.link`. It is a credential, which `docs/cli.md` now says: a script that captures the report treats it
  as a secret. It stays in the report because a script that starts `ink serve --json` has no other way to sign in.
- **Mail and `--json`.** With `--json` the sign-in mail of `--mail stdout` is written to stderr, so stdout is the one
  document. Without it, mail stays on stdout, where `docker logs` shows it.
- **Step-up on the dashboard.** Removing a site, removing a domain, claiming, rotating or releasing a repository (the
  first two show the webhook secret) need a passkey sign-in within the step-up window (0083), as org member changes
  and key approval do; a person with no passkey passes as before. **Left:** a call to the API is signed by a key,
  not a session, and a key's rights (`Right::Destroy`) are what it was approved with, itself behind a step-up; there
  is no second step-up at call time. A deploy key that may destroy is a choice made at enrolment.
- **Assets are revalidated.** `max-age=86400` kept the old faces and strokes for a day after `ink` was upgraded.
  They are now `cache-control: public, no-cache` with an `ETag` of the bytes, and a request that holds the tag gets
  `304`. A versioned address would need every address in the stylesheet to change; the tag does not. The drawn strokes
  are drawn once per process.
- **The log line has a minimum width** (35 columns, 40 with `--log-time local`), written at `Entry::render` and in
  `docs/cli.md`.
- **The contrast test reads the sheet.** The grounds it judges are the backgrounds and fills the stylesheet sets, and
  the text colours are read from the rules that set them, so a new ground is judged without the test knowing it.
- **The shoot driver.** A page's notes are one line with no control character, so a console message cannot forge a
  `=====SHOT` marker; a malformed address is a 404, not a crash; `npm ci` runs with `--ignore-scripts`.
