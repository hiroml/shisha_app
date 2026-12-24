# 実行側のDebianと揃える。新しいglibcでビルドすると、実行側で起動できない。
FROM rust:1-slim-bookworm AS builder
WORKDIR /app
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
COPY templates ./templates
COPY migrations ./migrations
RUN cargo build --release

FROM debian:bookworm-slim
WORKDIR /app
RUN apt-get update && apt-get install -y ca-certificates libssl3 && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/shisha-cellar /app/shisha-cellar
COPY static ./static
COPY migrations ./migrations
ENV BIND_ADDR=0.0.0.0:3000
EXPOSE 3000
CMD ["/app/shisha-cellar"]
