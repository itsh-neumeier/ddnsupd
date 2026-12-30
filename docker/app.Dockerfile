FROM node:22-trixie AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run check && npm run lint && npm run build

FROM rust:trixie AS rust
RUN apt-get update && apt-get install -y --no-install-recommends musl-tools && rm -rf /var/lib/apt/lists/* \
    && rustup target add x86_64-unknown-linux-musl
ENV CC_x86_64_unknown_linux_musl=musl-gcc
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ ./crates/
COPY migrations/ ./migrations/
COPY docs/openapi.json ./docs/openapi.json
COPY provider-engine/registry.json ./provider-engine/registry.json
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target cargo build --release --locked --target x86_64-unknown-linux-musl -p ddnsupd-api \
    && cp target/x86_64-unknown-linux-musl/release/ddnsupd-api /ddnsupd \
    && ! readelf -l /ddnsupd | grep -q INTERP

FROM gcr.io/distroless/static-debian13:nonroot@sha256:8ce6dd87e9823c5b48dcfb2c8604714ccb351ce59607327bcc4957448da279b5
WORKDIR /app
COPY --from=rust /ddnsupd /app/ddnsupd
COPY --from=web /src/web/build /app/web
COPY LICENSE /app/LICENSE
COPY THIRD_PARTY_NOTICES.md /app/THIRD_PARTY_NOTICES.md
COPY migrations/ /app/migrations/
ENV DDNSUPD_WEB_DIR=/app/web
ENV DDNSUPD_MIGRATIONS_DIR=/app/migrations
USER 10001:10001
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=20s --retries=3 CMD ["/app/ddnsupd", "healthcheck"]
ENTRYPOINT ["/app/ddnsupd"]
