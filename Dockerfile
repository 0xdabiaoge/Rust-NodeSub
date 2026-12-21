FROM node:22-bookworm-slim AS frontend
WORKDIR /web
COPY web .
RUN if [ -f package-lock.json ]; then npm ci --no-audit --no-fund; else npm install --no-audit --no-fund; fi && npm run build
FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY src src
COPY web web
COPY --from=frontend /web/app.js web/app.js
COPY deploy deploy
RUN cargo build --release --no-default-features --features server --bin nodesub
FROM debian:bookworm-slim
RUN mkdir -p /data /artifacts && chown 10001:10001 /data
COPY --from=build /app/target/release/nodesub /usr/local/bin/
USER 10001:10001
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/nodesub"]
