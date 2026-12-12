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
COPY tools/zhuyin.py tools/kana.py /tmp/
RUN python3 -c 'import json,subprocess; z=json.loads(subprocess.check_output(["python3","-c",open("/tmp/zhuyin.py").read()])); assert "水" in z["ㄕㄨㄟˇ"]; j=json.loads(subprocess.check_output(["python3","-c",open("/tmp/kana.py").read()])); assert "水" in j["みず"]' && rm /tmp/zhuyin.py /tmp/kana.py
EXPOSE 8080
VOLUME ["/data"]
ENTRYPOINT ["babelfish-web"]
