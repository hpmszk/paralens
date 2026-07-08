# ParaLens transaction API — multi-stage build for Railway.
# Builds only the `server` binary; the wallet engine (HyperSync) is not shipped.

FROM rust:1-slim AS builder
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

# Baked protocol-intel snapshot (refreshed by committing a new db/ snapshot —
# Railway redeploys on push). PROTOCOL_INTEL_PATH can still be overridden to a
# mounted volume when a live refresh pipeline lands.
COPY --from=builder /app/db/protocol_intel.morpho.json /app/db/protocol_intel.morpho.json
ENV PROTOCOL_INTEL_PATH=/app/db/protocol_intel.morpho.json
COPY --from=builder /app/db/wallet_profiles.morpho /app/db/wallet_profiles.morpho
ENV PROTOCOL_WALLET_PROFILES_DIR=/app/db/wallet_profiles.morpho

# Railway injects $PORT; the server defaults to 8080 if unset.
EXPOSE 8080
CMD ["server"]
