# Deploying the hosted product

Nothing here runs in a check or a test: no Cloudflare account exists in this repository's gates, so
every step below is the owner's. Each step says what it needs and what it makes, in the order they
can be run. The Worker is `crates/server/edge/app`; every name is in its `wrangler.toml`, and a step
that changes a name changes it there too.

Decisions behind it: 0201 (the Worker), 0132 (the queue), 0280 and 0281 (the build object), 0282
(the container), 0283 (the Cron tick and the consumer), 0372 and 0373 (what the builder may reach
and write).

## 0. What to have

| Need | What for |
|---|---|
| A Cloudflare account on the Workers Paid plan | Containers, Durable Objects with SQLite, Queues and Cron triggers need it |
| The account id | `CLOUDFLARE_ACCOUNT_ID`, when more than one account is on the login |
| An API token | `CLOUDFLARE_API_TOKEN`, with the scopes in the next table; or `wrangler login` for a first run |
| A zone for the product's domain, here `uses.ink` | the routes and the custom domains below |
| Node and `wrangler` 4.168.0 | the version `spikes/hosted/package.json` pins; `cargo xtask worker app` installs it under `target/hosted/node` |
| Rust with `worker-build` 0.9.0 | `wrangler deploy` runs `worker-build --release` from `[build]` |
| A container engine: docker, or podman with `WRANGLER_DOCKER_BIN` | `wrangler deploy` builds the builder image and pushes it to Cloudflare's registry |

Token scopes (account): Workers Scripts: Edit, D1: Edit, Workers R2 Storage:
Edit, Queues: Edit, Cloudflare Containers: Edit, Account Settings: Read. Zone: Workers Routes: Edit
and DNS: Edit on the product's zone (the custom domains make DNS records).

## 1. Names this deploy makes

| Thing | Name | Where it is set |
|---|---|---|
| Worker | `uses-ink` | `name` |
| D1 database | `uses-ink`, binding `DB` | `[[d1_databases]]`, `database_id` filled in step 2 |
| R2 bucket | `uses-ink-blobs`, binding `BUCKET` | `[[r2_buckets]]` |
| Queue | `uses-ink-wake`, producer binding `WAKE`, and its consumer | `[[queues.producers]]`, `[[queues.consumers]]` |
| Durable Objects | `NonceObject` (`NONCES`), `BuildObject` (`BUILDS`) | `[[durable_objects.bindings]]`, `[[migrations]]` v1 and v2 |
| Container | class `BuildObject`, image from `crates/port/build/container/image/Dockerfile` | `[[containers]]` |
| Cron | every minute | `[triggers]` |
| Secrets | `SEALING_KEY`, and `FORGE_TOKEN` for private forges | `wrangler secret put` |
| Variables | `ORIGIN`, `API_HOST`, `OPERATOR_KEYS`, and the optional limits, among them the gateway's write caps `BUILD_WRITE_BYTES`, `TENANT_WRITE_BYTES` and `TENANT_WRITE_WINDOW` (decision 0373) | `[vars]` |

## 2. The commands

Run them from `crates/server/edge/app` unless a step says the root.

1. **Log in.** `wrangler login`, or export `CLOUDFLARE_API_TOKEN` (and `CLOUDFLARE_ACCOUNT_ID`).
   Check with `wrangler whoami`.
2. **The database.** `wrangler d1 create uses-ink`. It prints a `database_id`; put it in
   `wrangler.toml`. This file keeps the all-zero id until then, so a deploy without this step fails
   rather than writing to a database it did not mean to.
3. **The bucket.** `wrangler r2 bucket create uses-ink-blobs`.
4. **The queue.** `wrangler queues create uses-ink-wake`.
5. **The migrations.** From the root, `cargo xtask worker migrations` writes them to
   `target/hosted/app/migrations`; then, here, `wrangler d1 migrations apply DB --remote`. A
   second run applies only what is new.
6. **The sealing key.** `openssl rand -hex 32 | wrangler secret put SEALING_KEY`. A lost key makes
   every sealed credential unreadable: keep a copy where the owner keeps the others.
7. **The forge token (optional).** `wrangler secret put FORGE_TOKEN`: a read-only token for the
   forge hosts a build may fetch from. The egress handler attaches it only to the two requests of a
   git fetch of the build's own repository (decision 0372); every other request to a forge is
   refused with `403` and `build.egress.refused`, a line in the Worker's log and an event in the
   build's log. Without the secret the same two requests are sent with no credential, so a public
   repository builds and a private one is refused by the forge.
8. **The operator.** `ink login --data <folder> --label <name>` on the machine that will operate
   the product; paste the public line it adds to `<folder>/operator-keys` into `OPERATOR_KEYS` in
   `[vars]`. Set `ORIGIN` and `API_HOST` to the product's hosts.
9. **Validate.** `wrangler deploy --dry-run --containers-rollout none` builds the Worker and checks
   the configuration without the container engine; `cargo xtask worker app` runs the same, plus the
   Worker in workerd, and is part of the gate.
10. **Deploy.** `wrangler deploy`. It builds the Worker, builds the builder image with the engine
    from step 0 (the first build takes minutes: it compiles the pipeline on musl), pushes the image
    and rolls the container out. `--containers-rollout gradual` rolls it out in steps.
11. **Routes.** Add them to `wrangler.toml` before step 10 (they are not in the file because
    `wrangler dev` would take the first route's host for every local request):

    ```toml
    routes = [
        { pattern = "uses.ink", custom_domain = true },
        { pattern = "api.uses.ink", custom_domain = true },
        { pattern = "*.uses.ink/*", zone_name = "uses.ink" },
    ]
    ```

    With the zone on another account, make the same routes in the dashboard.
12. **Look.** `wrangler tail` while `ink publish` of a git site runs: a `tick:` line every minute,
    a `watch:` line with the sites polled, and a `wake:` line each time the queue is read.

## 3. What to see on the first deploy

These are the things only a real account can show, in the order a build meets them. Each failure
has one line in `wrangler tail` that names it.

| First sight | If it does not happen |
|---|---|
| `ctx.exports` exists | `build ...: ctx.exports is undefined`: the compatibility date is before 2025-11-17 |
| The container starts and `/health` answers | `the builder did not answer /health in 300 tries`: the image does not start; run it with podman as `crates/runtime/build/image/tests/podman.rs` does |
| The builder reaches `blobs.internal` and nothing else | a `403` in the builder's events for another name: the container asked for something the handler does not answer; this is the isolation working |
| The deploy's manifest and blobs are read back | `the builder said it stored ... and the store does not hold it` |
| The live log follows a build | `GET /v1/builds/{id}/log` answers `202` while it runs and the stored log after |

## 4. Limits worth knowing

- A git source needs a `Remote` in the image that fetches through the forge hosts, which the
  handler forwards (its own repository only, 0372) but the image does not yet use, and no forge
  host is listed for the handler yet: a git job answers `failed` with the reason.
  Bundles (`ink push`) build today.
- A builder's writes through the blob gateway are capped per build (`BUILD_WRITE_BYTES`, 512 MiB)
  and per site over a window (`TENANT_WRITE_BYTES`, 2 GiB, `TENANT_WRITE_WINDOW`, a day). A body
  past the room left is cut off as it arrives: `413` for the build's cap, `429` for the site's,
  both with `build.gateway.quota` and an event in the build's log. Every blob a build writes is
  queued for the collector of 0150, and a deploy that names it takes it off, so a failed build
  leaves nothing after the grace (`--blob-grace`, 900 seconds). The count is checked and
  recorded in one statement per blob, so concurrent writes cannot both pass; a blob already
  stored is counted but not queued. The ledger (`gateway_write`, migration 331) keeps rows for
  seven days: apply the migrations (step 5) before the Worker that writes to it.
- A build held back because its handle is busy is released to the queue with its attempt count, and
  each hand-out counts: a build that waits behind a long one can run out of its three attempts.
- Each Cron tick polls `WATCH_SITES` sites (50) from a window that moves by that many each minute,
  so a watched site is asked every `ceil(sites / 50)` minutes.

## 5. Deploying a change to the wire between the Worker and a Durable Object

The Worker and the `NonceObject` class are one module, so one `wrangler deploy` ships both and
a request never meets one of each. That is the case to rely on. A rolling or gradual deploy, or a
Worker that is rolled back while an object stays loaded, can put an old side beside a new one for
a while, so the wire reads loosely in both directions (decision 0370):

1. **Order.** If the two must be deployed apart, deploy the object's class first (a Worker that
   still sends the old body is understood), then the Worker. The other order is the one that hurts:
   a new Worker sends `act` and an old object takes a release for a claim, which keeps the pair
   until its window ends. The Worker reads that answer as `Released::Kept`, not as an error.
2. **What each side accepts.** The object treats a body with no `act` as a claim, answers it in
   the shape an old Worker reads (the bare answer), and ignores fields it does not know. The Worker
   always sends `act`, reads the bare answer of an old object as a claim's, and ignores fields it
   does not know.
3. **Adding a field.** Add it as optional with a default, send it, and make the reader ignore
   it when it is absent. Remove a field only a deploy after nothing sends it.
