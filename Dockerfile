# syntax=docker/dockerfile:1

FROM rust:1.92-bookworm AS builder
WORKDIR /app

# Cap parallel jobs so compilation stays comfortable on 3.7 GiB RAM hosts
ENV CARGO_BUILD_JOBS=2

# 1. Pre-build third-party dependencies (cached unless Cargo.toml / Cargo.lock changes)
COPY Cargo.toml Cargo.lock* ./
COPY crates/vce-core/Cargo.toml crates/vce-core/Cargo.toml
COPY crates/vce-server/Cargo.toml crates/vce-server/Cargo.toml
RUN mkdir -p crates/vce-core/src crates/vce-server/src crates/vce-server/static \
    && echo "pub fn _dummy() {}" > crates/vce-core/src/lib.rs \
    && echo "fn main() {}" > crates/vce-server/src/main.rs \
    && touch crates/vce-server/static/.keep

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release --bin vce-server \
    && rm -rf crates/vce-core/src crates/vce-server/src crates/vce-server/static

# 2. Build actual workspace crates (reuses pre-compiled dependencies)
COPY crates ./crates
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    touch crates/vce-core/src/lib.rs crates/vce-server/src/main.rs \
    && cargo build --release --bin vce-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl tzdata \
    && ln -snf /usr/share/zoneinfo/Asia/Ho_Chi_Minh /etc/localtime \
    && echo "Asia/Ho_Chi_Minh" > /etc/timezone \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 vceapp \
    && mkdir -p /data/exams \
    && chown -R vceapp:vceapp /data

COPY --from=builder /app/target/release/vce-server /usr/local/bin/vce-server

USER vceapp
WORKDIR /data

ENV BIND_ADDR=0.0.0.0:8080 \
    DATABASE_URL=sqlite:///data/vcesimulator.db?mode=rwc \
    EXAMS_DIR=/data/exams \
    RUST_LOG=info \
    TZ=Asia/Ho_Chi_Minh

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/healthz || exit 1

CMD ["/usr/local/bin/vce-server"]
