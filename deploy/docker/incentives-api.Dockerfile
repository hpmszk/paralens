# ParaLens incentives API (apps/incentives-api) — multi-stage build.
#
# Read-only HTTP over stored incentive runs. Stateless apart from its store:
# set DATABASE_URL (Postgres run store; migrations run on boot) and
# INCENTIVES_API_KEY (the bearer the web app sends). Listens on $PORT.
#
# Build from the repository root:
#   docker build -f deploy/docker/incentives-api.Dockerfile -t paralens-incentives-api .

# Builder and runtime must share a Debian release: a binary linked against the
# builder's glibc will not start on an older one (trixie builds, bookworm fails).
FROM lukemathwalker/cargo-chef:latest-rust-1-trixie AS chef
WORKDIR /app

# Dependency graph only, so the cook layer below is reused until a manifest
# changes rather than on every source edit.
FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config \
    && rm -rf /var/lib/apt/lists/*
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json -p paralens-incentives-api
COPY . .
RUN cargo build --release -p paralens-incentives-api --bin incentives_api

# ---- runtime ----
FROM debian:trixie-slim AS runtime
WORKDIR /app
# ca-certificates for TLS to Postgres and object storage.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/incentives_api /usr/local/bin/incentives_api
ENV PORT=8090
EXPOSE 8090
CMD ["incentives_api"]
