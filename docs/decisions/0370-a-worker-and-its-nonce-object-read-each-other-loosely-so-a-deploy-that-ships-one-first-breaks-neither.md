---
number: "0370"
title: "A Worker and its nonce object read each other loosely, so a deploy that ships one first breaks neither"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

## 0370 A Worker and its nonce object read each other loosely, so a deploy that ships one first breaks neither

Built (2026-11-28). A review of 0251's release found that the nonce object takes a new `act` field (claim or release)
in its JSON body, so the Worker and the object had to deploy together. They are one module and `wrangler deploy` ships
them as one, but a gradual rollout or a rollback leaves an old object beside a new Worker, or the reverse, for a
while. This makes each side read the other's older or newer shape, and says the order to deploy in when they are
shipped apart (`docs/hosted-deploy.md`, section 5).

- **The object reads loosely.** A body with no `act` is a claim. A field it does not know is ignored (`Wire` has no
  `deny_unknown_fields`). A body with no `act` comes from a Worker from before releases, which reads a bare answer
  (`"fresh"`, `{"quiet":{"seconds":3}}`), so it is answered in that shape. A body with `act` is answered with `Told`.
- **The Worker writes strictly and reads loosely.** It always sends `act`. `Told::read` takes `Told` or, when that does
  not parse, the bare answer of an old object, which is a claim's. A field it does not know is ignored.
- **A release that meets an old object is `Kept`, not an error.** An old object ignores `act`, so it claims the pair
  and answers a claim. `Told::released` reads that as `Released::Kept`, the answer the trait has for a store that
  cannot forget: the pair stays until its window ends, which is what happened. The webhook's retry is then taken as a
  replay, as it was before 0251, and no request fails for the skew.
- **Order, when they are shipped apart.** The object's class first, then the Worker. A new object serves an old Worker
  fully; a new Worker against an old object loses only the release.
- **Tests.** `crates/server/edge/worker/tests/nonces.rs` posts the old body to the new object and reads its answer as
  an old Worker does, posts a body with an unknown field, reads a release body as an old object does (it reads the key
  and nonce and nothing else) and the bare answer it gives back as the Worker does. The whole run of the nonce suite
  against the object in workerd (`cargo xtask worker nonce`) is unchanged.

**Left.** The skew is closed for this field only. A later field of the wire follows the rule in the deploy doc:
optional with a default, sent, ignored when absent.
