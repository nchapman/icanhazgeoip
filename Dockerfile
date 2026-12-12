FROM rust:1.99.0-trixie AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY templates ./templates
COPY fonts ./fonts
RUN cargo build --locked --release --bin icanhazgeoip

FROM maxmindinc/geoipupdate:v8.0.0 AS maxmind

FROM debian:trixie-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates mmdb-bin \
    && rm -rf /var/lib/apt/lists/*
COPY --from=maxmind /usr/bin/geoipupdate /usr/local/bin/
COPY --chmod=755 scripts/entrypoint.sh scripts/update-geoip.sh /usr/local/bin/
COPY --from=builder /src/target/release/icanhazgeoip /usr/local/bin/

ENV GEOIP_DIR=/data BIND_ADDR=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
