---
number: "0282"
title: "A hosted build runs in a container with no internet and no credential, and the host checks what it stored"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

## 0282 A hosted build runs in a container with no internet and no credential, and the host checks what it stored

Built (2026-11-28), B2 of `docs/hosted.md`. The real container start and the Cloudflare transport are
the owner's to run (no account exists here); everything else runs against the fake and a real image in
podman.

- **The adapter.** `uses-ink-build-container` is the build port over a `Containers` port with three
  calls: `start` (with no internet), `post` (one job, answered as a stream) and `stop`. `Container::run`
  says `Started`, relays the builder's events, stops the container whatever happened, and says
  `Finished` with the status it worked out. A failure to stop after a failed build is `Error::Stuck`,
  which keeps both.
- **The wire.** The job is one JSON object (`Job`): the build, the trigger, a git URL or a bundle tree,
  the pin and the base URL. It names no tenant and no credential. The answer is NDJSON: a line for each
  event, in the format of the stored log (0079), and a last line `{"done": ...}` that is `built` (with
  the manifest's hash), `refused` or `failed` (with the error and its causes as text). A line over a
  limit, more events than a limit, or an answer that ends without a last line is a typed error.
- **Relayed events.** `build::Event` is write-only: the model's diagnostics have no `Deserialize`. The
  host keeps each event of the builder as `Event::Relayed { was, body }`, its tag and fields as
  written, so the live log and the stored log carry them verbatim. The builder's own `started` and
  `finished` are dropped for the host's, which are typed. Reversal: when the model reads back, a
  relayed event becomes the variant it names and `Relayed` stays for tags a newer builder says.
- **No credential in the builder.** The container starts with `enableInternet: false`. The names it may
  reach are registered with the object's outbound interception, and the handler is the Worker's own
  default entrypoint with props that only the object can set (0037, `spikes/workers`). The handler
  answers `blobs.internal` with `Gateway` over R2 for the tenant in the props, so the tenant is not in
  anything the builder sends and R2 credentials are never in the container. A forge name is forwarded
  with the secret `FORGE_TOKEN` added, `GET` and `HEAD` only. Any other name is `403`.
- **The host checks, it does not trust.** After `done: built` the adapter reads the manifest blob and
  every blob it names back from the store (each read verifies its hash), and refuses a deploy whose
  manifest is no manifest (`Error::Manifest`) or names a blob the store does not hold
  (`Error::Absent`). The gateway also refuses a write whose bytes do not hash to its name (`409`).
- **Timeout kills.** The read of the answer races `Clock::sleep(wall)`; at the wall the build is
  `Error::TimedOut`, the container is stopped, and the log still ends with `Finished { Failed }`. The
  object passes the machine's wall time minus 30 s, so the adapter ends the build before the reaper.
- **The fake.** `Fake` in `build/process` is a `Containers` that runs the same `Runner` the image runs,
  in this process, over the gateway, with its answer cut into small pieces. The build port's suite runs
  against it, over bundles in the tenants' blobs, with four more modes for a builder that hangs, lies
  about its manifest, drops a blob or names another blob as the manifest. The suite compares what a
  build adds with what was there, so a source that lives in the blobs is allowed.
- **The image.** `crates/port/build/container/image/Dockerfile` builds `uses-ink-build-image` (in
  `crates/runtime/build/image`: it depends on the pipeline, which the port layer may not): a static
  musl binary on busybox, user 65532, read-only root, a tmpfs `/tmp`, a `/health` for the healthcheck
  and `POST /build` for the job. One build runs at a time (`409` otherwise). Its blob client is blocking
  HTTP to `GATEWAY` with no proxy and no redirect. A podman test (`tests/podman.rs`, ignored) builds
  the image, runs it read-only with every capability dropped, serves the gateway from the test and runs
  the adapter against it: a fixture site builds, a broken one is refused and stores nothing.
- **Not here.** A git source: the image holds no `Remote`, so a git job answers `failed` and says so;
  fetching needs the forge hosts through the handler, which is wired, and a `Remote` over `gix` in the
  image, which is not. The Cloudflare transport (`builds/cloud.rs`) and the egress handler compile for
  wasm and are covered by the owner's first deploy, whose checklist is `docs/hosted-deploy.md`.
