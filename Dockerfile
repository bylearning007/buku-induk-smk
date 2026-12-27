# --- Build stage ---
FROM rust:1.82-slim-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
COPY templates ./templates
COPY static ./static
COPY migrations ./migrations
RUN cargo build --release

# --- Runtime stage ---
FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd -m -u 10001 smk
WORKDIR /app
COPY --from=builder /app/target/release/buku-induk-smk /app/buku-induk-smk
RUN mkdir -p /app/data /app/uploads /app/backups && chown -R smk:smk /app
USER smk
ENV PORT=8080
ENV HOST=0.0.0.0
EXPOSE 8080
CMD ["/app/buku-induk-smk"]
