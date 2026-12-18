# syntax=docker/dockerfile:1
# The `paralens` binary in a distroless image. Build from the repository root:
#   docker build -f deploy/Dockerfile -t paralens .
# The Rust version matches rust-toolchain.toml.

FROM rust:1.98.1-slim-bookworm AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake clang pkg-config \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p paralens \
 && cp target/release/paralens /paralens

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /paralens /usr/local/bin/paralens
COPY serving.json /app/serving.json
COPY eval/baseline.json /app/eval/baseline.json
WORKDIR /app
ENV PARALENS_DATA_DIR=/data PARALENS_LOG_FORMAT=json
USER nonroot
ENTRYPOINT ["/usr/local/bin/paralens"]
CMD ["serve", "--addr", "0.0.0.0:8080"]
