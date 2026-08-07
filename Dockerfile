# ParaLens transaction API — multi-stage build.
# Builds only the `server` binary; the wallet engine (HyperSync) is not shipped.

FROM rust:1-slim AS builder
WORKDIR /app

# System deps for building (rustls uses ring; no OpenSSL needed).
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    && rm -rf /var/lib/apt/lists/*

# Copy the workspace and build the release server binary. (A dependency-cache
# layer is skipped for simplicity; CI/PaaS builders cache the builder layer.)
COPY . .
RUN cargo build --release --bin server

# ---- runtime ----
FROM debian:bookworm-slim AS runtime
WORKDIR /app

# ca-certificates is required for outbound TLS to the QuickNode RPC endpoint.
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/server /usr/local/bin/server

# The server reads $PORT and defaults to 8080. Set QUICKNODE_RPC_URL (a trace +
# prestate capable archive endpoint) and API_KEY at run time.
EXPOSE 8080
CMD ["server"]
