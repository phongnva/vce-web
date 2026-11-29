# syntax=docker/dockerfile:1

FROM rust:1.92-bookworm AS builder
WORKDIR /app

# Cap parallel jobs so compilation stays comfortable on 3.7 GiB RAM hosts
ENV CARGO_BUILD_JOBS=2

COPY Cargo.toml Cargo.lock* ./
COPY crates ./crates

RUN cargo build --release --bin vce-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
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
    RUST_LOG=info

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/healthz || exit 1

CMD ["/usr/local/bin/vce-server"]
