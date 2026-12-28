# browsPriv Rust server image.
#
# Multi-stage build: a Rust builder compiles the workspace, the runtime stage
# keeps only the release binary on a slim Debian base and runs as a non-root
# user. Build from the repository root (the build context must include the
# whole Cargo workspace):
#
#   docker build -f docker/server.Dockerfile -t browspriv-server .
#
# Base tags are pinned to exact minor versions. Digest pinning is a follow-up:
# it requires pulling the images, which is done in CI (PRD 15.1).

# syntax=docker/dockerfile:1

# ---------------------------------------------------------------------------
# Build stage
# ---------------------------------------------------------------------------
FROM rust:1.100-slim-bookworm AS builder

# zstd-sys compiles bundled C sources, so the builder needs a C toolchain.
RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential pkg-config ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Manifests first so dependency compilation is cached when only sources change.
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates

# Cache mounts keep the registry and the target directory across builds without
# baking them into a layer. The binary is copied out of the cache inside the
# same RUN because cache mounts are not part of the image.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    cargo build --release --locked -p browspriv-server \
    && cp target/release/browspriv-server /build/browspriv-server

# ---------------------------------------------------------------------------
# Runtime stage
# ---------------------------------------------------------------------------
FROM debian:bookworm-slim AS runtime

# curl backs the HEALTHCHECK; ca-certificates keeps outbound TLS working.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

# Fixed non-root identity. The data volume must be readable by this user
# (world-readable files, or chown 10001 on the host side).
RUN groupadd --system --gid 10001 browspriv \
    && useradd --system --uid 10001 --gid browspriv --home-dir /app --shell /usr/sbin/nologin browspriv

WORKDIR /app

COPY --from=builder --chown=browspriv:browspriv /build/browspriv-server /usr/local/bin/browspriv-server

USER browspriv

# Index and store defaults match the server's built-in defaults
# (crates/server/src/state.rs). The rules directory points at the v2 rules
# store the demo data ships (the built-in default is data/eligibility/v1);
# compose or the deployment environment can override any of them.
ENV BROWS_PRIV_INDEX_DIR=/data/indexes/v2 \
    BROWS_PRIV_STORE_DIR=/data/parsed/v1 \
    BROWS_PRIV_RULES_DIR=/data/eligibility/v2 \
    BROWS_PRIV_ADDR=0.0.0.0:8080

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
    CMD ["curl", "-fsS", "http://127.0.0.1:8080/healthz"]

ENTRYPOINT ["browspriv-server"]
