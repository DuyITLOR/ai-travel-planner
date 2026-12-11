# syntax=docker/dockerfile:1.7
# apps/api (Rust, axum). Build context: repo root (deploy/docker-compose.yml).

FROM rust:1.100.0-slim-bookworm AS build
# 1 on the shared VPS keeps rustc under ~1 GB; raise it on a bigger machine.
ARG CARGO_BUILD_JOBS=1
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
WORKDIR /src/apps/api
COPY apps/api/Cargo.toml apps/api/Cargo.lock apps/api/rust-toolchain.toml ./
COPY apps/api/src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/apps/api/target \
    cargo build --release --locked --bin atp-api \
    && cp target/release/atp-api /usr/local/bin/atp-api

FROM debian:bookworm-slim
# rustls-platform-verifier reads the system roots (Supabase JWKS, LLM gateway, Open-Meteo).
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 atp
COPY --from=build /usr/local/bin/atp-api /usr/local/bin/atp-api
USER atp
ENV PORT=4000
EXPOSE 4000
CMD ["atp-api"]
