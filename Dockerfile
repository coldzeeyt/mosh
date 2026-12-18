# Mosh API + gateway, serving the built web client. Used by docker compose and Railway.

FROM node:22-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY server/ server/
COPY sfu/ sfu/
RUN cargo build --release -p mosh-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=server /src/target/release/mosh-server /usr/local/bin/mosh-server
COPY --from=web /src/web/build /app/web
ENV STATIC_DIR=/app/web PORT=8080 RUST_LOG=info
EXPOSE 8080
CMD ["mosh-server"]
