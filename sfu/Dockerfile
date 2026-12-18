# Mosh media server (SFU). Build from the repo root:
#   docker build -f sfu/Dockerfile -t mosh-sfu .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY server/ server/
COPY sfu/ sfu/
RUN cargo build --release -p mosh-sfu

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/mosh-sfu /usr/local/bin/mosh-sfu
ENV PORT=8081 SFU_UDP_PORT=50000 RUST_LOG=info
EXPOSE 8081 50000/udp 50000/tcp
CMD ["mosh-sfu"]
