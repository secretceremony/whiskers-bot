# Multi-stage build for Linux deployment (e.g., Oracle Cloud Always Free).
FROM rust:1-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libopus-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY Cargo.toml ./
COPY src ./src
# Build release binary without macOS-specific .cargo/config.toml
RUN cargo build --release

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libopus0 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /opt/whiskers
COPY --from=builder /app/target/release/sp-tts-bot /opt/whiskers/sp-tts-bot
COPY characters.toml pronunciation.toml ./

# Mount .env and state.json at runtime:
#   docker run -d --restart unless-stopped --name whiskers \
#     --env-file .env -v $(pwd)/state.json:/opt/whiskers/state.json whiskers
CMD ["/opt/whiskers/sp-tts-bot"]
