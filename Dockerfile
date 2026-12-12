FROM rust:1-bookworm AS build
WORKDIR /app
COPY . .
RUN cargo build --release --features web --bin babelfish-web
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates python3 python3-venv opencc unicode-data skkdic && python3 -m venv /opt/tts && /opt/tts/bin/pip install --no-cache-dir edge-tts && rm -rf /var/lib/apt/lists/*
ENV PATH="/opt/tts/bin:$PATH"
COPY --from=build /app/target/release/babelfish-web /usr/local/bin/babelfish-web
COPY tools/backup.py /usr/local/bin/babelfish-backup
RUN chmod 755 /usr/local/bin/babelfish-backup
EXPOSE 8080
VOLUME ["/data"]
ENTRYPOINT ["babelfish-web"]
