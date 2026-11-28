# syntax=docker/dockerfile:1
#
# The hosted builder image (decision 0282): the pipeline of `ink build` behind a tiny HTTP entry,
# one static binary on busybox, run by Cloudflare Containers.
#
#   podman build --format docker -f crates/port/build/container/image/Dockerfile -t uses-ink-builder .
#   podman run --read-only --tmpfs /tmp --network none --cap-drop all -p 8080:8080 uses-ink-builder
#
# The container has no credential and, hosted, no internet: it reaches only the names the Worker's
# egress handler answers for. `GATEWAY` says where the blobs are (default `http://blobs.internal`),
# `BUILDER_PORT` which port to listen on (default 8080). It writes nothing to its disk.

# The toolchain tag equals `channel` in rust-toolchain.toml; `cargo xtask layout` checks it.
FROM rust:1.100.0-alpine3.24@sha256:8d0e82abfdf9a38071e07cabc5afba4ddbe077631a80e4e742a760c38beadc33 AS build

# A C compiler for the tree-sitter grammars; nothing else links C.
RUN apk add --no-cache build-base

ENV RUSTUP_TOOLCHAIN=1.100.0 \
    CARGO_INCREMENTAL=0 \
    CARGO_TERM_COLOR=never \
    RUSTFLAGS="--remap-path-prefix=/src=/build --remap-path-prefix=/usr/local/cargo=/cargo"

WORKDIR /src
COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --locked --profile dist --package uses-ink-build-image --bin builder \
 && install -D target/dist/builder /out/builder

FROM busybox:1.37.0-musl@sha256:f6a95d611e0a8780fabdb2aec43e31275b2720dfefa3e41b16835bfc42454478

# busybox is here for its `wget`, which the healthcheck uses; the builder itself needs nothing.
COPY --from=build /out/builder /usr/local/bin/builder

USER 65532:65532
ENV HOME=/tmp
WORKDIR /tmp

EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget -q -O /dev/null "http://127.0.0.1:8080/health" || exit 1

ENTRYPOINT ["builder"]
