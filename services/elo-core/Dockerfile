# Multi-stage Dockerfile for Elo Core (ARM64 + AMD64 compatible)
# Targets minimal CPU/RAM footprint on Oracle Cloud ARM64 + Dokploy.

FROM rust:alpine AS builder
WORKDIR /app

# Mitiga stack overflow do rustc/LLVM no musl (SIGSEGV em builds release com LTO)
# e limita a concorrência para reduzir o pico de RAM do build.
ENV RUST_MIN_STACK=33554432 \
    CARGO_BUILD_JOBS=2

RUN apk add --no-cache musl-dev build-base perl pkgconfig

# Cache dependencies first
COPY Cargo.toml Cargo.lock* ./
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src

# Build real source + include SQLx migrations
COPY src ./src
COPY migrations ./migrations
RUN touch src/main.rs && cargo build --release

FROM alpine:3.21 AS runner
WORKDIR /app

LABEL org.opencontainers.image.title="Elo Core" \
      org.opencontainers.image.description="Elo Sales autonomous SDR core engine in Rust" \
      org.opencontainers.image.licenses="MIT"

RUN apk add --no-cache ca-certificates wget \
    && addgroup -S -g 1001 elo \
    && adduser -S -u 1001 -G elo elo

COPY --from=builder /app/target/release/elo-core /usr/local/bin/elo-core
COPY --from=builder /app/migrations /app/migrations

USER elo

ENV ELO_BIND_ADDR=0.0.0.0:8080 \
    ELO_MIGRATIONS_DIR=/app/migrations \
    ELO_SIMULATION_MODE=true \
    ELO_AUTO_SEND_ENABLED=false \
    RUST_LOG=info,elo_core=info

EXPOSE 8080

HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=5 \
    CMD wget -qO- http://127.0.0.1:8080/health || exit 1

ENTRYPOINT ["/usr/local/bin/elo-core"]
