# ParaLens transaction API — multi-stage build for Railway.
# Builds only the `server` binary; the wallet engine (HyperSync) is not shipped.

FROM rust:1-slim-bookworm AS builder
WORKDIR /app

# System deps for building (rustls uses ring; no OpenSSL needed).
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    && rm -rf /var/lib/apt/lists/*

# Copy the full crate and build the release server binary. (A dependency-cache
# layer is skipped for simplicity; Railway caches the builder layer between
# deploys.)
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

# Railway injects $PORT; the process must listen on it for /health probes.
# For live /analyze set QUICKNODE_RPC_URL (or TRACE_RPC_URL / CHAINNODES_API_KEY)
# as a Railway service variable (.env is not copied into the image).
# Optional: API_KEY, ETH_RPC_URL, PARALENS_CHAIN, TX_REPORT_CACHE_DIR.
EXPOSE 8080
CMD ["server"]
