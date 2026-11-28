---
number: "0371"
title: "A Worker that cannot start tells a caller a code and a fix, and its log tells the operator why"
status: built
date: 2026-11-28
area: security
supersedes: []
---

## 0371 A Worker that cannot start tells a caller a code and a fix, and its log tells the operator why

Built (2026-11-28). A review found that `Unstarted::respond` (the isolate could not start) and `Wired::unready` (the
control plane could not make the operator's account) answered an anonymous caller with the whole chain of causes. The
chain names bindings (`BUCKET`, `DB`), variables, and what the platform said of them, which is a map of the deploy for
anyone who can send one request.

- **The answer is a code, its message and a fix.** `503` with the API's problem body: `problem` is the code,
  `message` is one sentence that names no binding, variable or host, `causes` is empty, and `fields.fix` is `the
  operator log has the cause`. The codes are `worker.variables.unusable`, `worker.binding.missing`,
  `worker.limits.unusable`, `worker.sealing.unusable` and `worker.control.unready`, each in the catalog
  (`crates/core/diag/catalog.toml`) with fault `operator`. They are `503`, not `500`: the Worker is not broken for this
  request, it is not ready, and a retry after the operator's fix works.
- **The log has the whole chain.** `Unserved` (in `edge-worker`, so it runs natively under test) is the failure with its
  kind and the chain of every cause, and `Unserved::line` is one JSON object: `{"event":"worker.unserved","code":...,
  "chain":[...]}`. The shell writes it with `console.error`.
- **Once while the failure lasts.** A start that fails is tried again by the next request, so a line on each would be
  one per request. `Seen` says a failure when it is not the one said last, and a start that works clears it, so the next
  failure is said again. `Wired::lines` hands the control plane's lines to the shell, which writes them after the
  answer is made.
- **No operator route.** The recommendation allowed a signed operator call to read the chain from a status route "if
  one exists already". None does, and when the start fails there is no API to answer one. It is not added: the log is the
  operator's channel (`wrangler tail`).
- **Not covered.** An error that a Durable Object or the queue consumer throws is not a response body: the platform
  answers a generic failure and the chain stays in the log (`worker::Error`), so it is not a leak. It is the same
  platform line, so those chains are not typed and not once-only.
- **Tests.** `crates/server/edge/worker/tests/api.rs` makes an API whose rows have no migrations: the answer is `503`
  with `worker.control.unready`, carries none of the causes, the log line carries them, and a second request says
  nothing more. A second test checks every code is in the catalog, that a binding name in the error is in no byte of
  the answer and in the log, and the once rule. `crates/surface/cli/tests/hosted_builds.rs` starts the Worker in
  workerd without its sealing key: the body has no `SEALING_KEY`, the log has it with the code, and a repeated request
  adds no line.
