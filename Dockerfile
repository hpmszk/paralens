# Build stage
FROM rust:1.82-slim as builder

WORKDIR /app

# Install dependencies for building
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Copy manifest files
COPY Cargo.toml Cargo.lock ./

# Copy source code
COPY src ./src
COPY migrations ./migrations

# Build the application (main + bins)
RUN cargo build --release --bins

# Runtime stage
FROM debian:bookworm-slim

WORKDIR /app

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

# Copy binaries from builder
COPY --from=builder /app/target/release/paralens /app/paralens
COPY --from=builder /app/target/release/normalize_consumer /app/normalize_consumer
COPY --from=builder /app/target/release/behavior_engine /app/behavior_engine
COPY --from=builder /app/target/release/api_server /app/api_server

# Copy migrations for runtime execution
COPY migrations ./migrations

# Create a non-root user
RUN useradd -m -u 1000 appuser && chown -R appuser:appuser /app
USER appuser

# Expose port (if needed for future HTTP server)
EXPOSE 8080

# Run the application (default: ingest)
CMD ["./paralens"]
