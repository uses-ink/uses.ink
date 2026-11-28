---
number: "0372"
title: "A build's egress reaches its own repository's two git requests, and the forge credential goes nowhere else"
status: built
date: 2026-11-28
area: security
supersedes: []
---

## 0372 A build's egress reaches its own repository's two git requests, and the forge credential goes nowhere else

Built (2026-11-28). The egress handler of 0282 answered a forge host with the Worker's `FORGE_TOKEN` added, `GET` and
`HEAD` of any path. A builder could therefore read any path of a listed forge host with the operator's credential,
including another tenant's private repository the token could see.

- **The scope is the job's repository.** `Repo` (`uses-ink-build-container`) is a lower-case host and a path of at
  least two plain segments (`owner/name`, or more for a subgroup), parsed from the git source of the request; a
  trailing `.git` is not part of it. `Spec.repo` carries it to the handler in the props, which only the build object can
  set. A host is intercepted only when the operator lists it (`Settings.forges`, empty today) and is the repository's own
  host.
- **What is allowed.** `Repo::check` allows exactly `GET /{path}(.git)?/info/refs?service=git-upload-pack` and
  `POST /{path}(.git)?/git-upload-pack` (no query), on the exact host, with no user name and no port. Fetch over smart
  HTTP needs the POST, which the old gate refused. Everything else is `Refused`: another path, `..` or an encoded
  `%2e` or `%2F`, a doubled or trailing slash, an upper-case host or path, a query other than the exact one,
  `git-receive-pack`, any other method.
- **The credential is attached after the check.** `Forge::forward` checks, then builds the request to send from the
  checked parts (`https`, the repository's host, the checked path and query, the headers a fetch needs: `accept`,
  `content-encoding`, `content-type`, `git-protocol`, `user-agent`) and puts the `Credential` on that request only.
  The builder's own `Authorization`, cookies and `Host` are not forwarded, so a refused request never meets the
  credential. A `Credential` prints as `Credential(<redacted>)`.
- **No redirect.** The forward uses `redirect: manual`, and a 3xx answer is `Refused::Redirect`, as 0250's policy for
  a build says: none.
- **No secret set is no credential, not a refusal.** A Worker without `FORGE_TOKEN` sends the same two requests with no
  `Authorization`, so a public repository builds and a private one is refused by the forge. The old handler refused
  everything; the secret is documented as optional.
- **A refusal is typed and in the log.** The answer is `403` with the code `build.egress.refused` (catalog, fault
  `ours`), a reason and the fix line. The handler runs apart from the build, so it tells the build object
  (`POST /note`), which puts the event `egress-refused` in the live log at once, and in the settled log before the
  builder's last event (`Building::note`, `Building::noted`, the `Streamed` sink). A failure to tell is logged
  and does not change the answer.
- **Tests.** `crates/port/build/container/tests/reach.rs` runs the two allowed requests through a recording forge:
  they carry the credential and only a fetch's headers. Thirty-three other requests (another repository on the
  host, `..`, encoded slashes, query tricks, an upper-case host, a user name, a port, other methods, the receive-pack
  service) are refused and the recording forge holds nothing, so the token was never attached. A redirect is refused,
  and a forge with no credential is asked without one. `crates/server/edge/worker/tests/builds.rs` covers the log
  event. The Worker glue (`egress.rs`) is a shell around these and compiles for wasm; workerd cannot run a container,
  so its first run is the owner's (`docs/hosted-deploy.md`).

**Left.**

- **The pinned ref is not enforced at the HTTP level.** The ref a build fetches is in the pkt-lines of the POST body,
  which would have to be parsed to hold a build to its pinned commit. The repository is the scope; the ref is not.
- **One credential.** `FORGE_TOKEN` is the Worker's own, so it can read whatever the token can read of the repository
  named. The next step is per-tenant forge credentials: a `Credential` chosen per repository claim (the proof the
  tenant made of owning the repository, 0110 to 0113) in `Forge::new`, in place of the one secret. The type is already
  the seam: the handler would read the claim of the build's site and unseal its credential through the secret port.
- **No forge host is listed.** The image has no `Remote` yet (0282), so `Settings.forges` is empty and nothing is
  intercepted; this decision makes the first listing safe.
