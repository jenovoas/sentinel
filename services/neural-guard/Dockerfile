FROM docker.io/library/debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3t64 libelf1 zlib1g libzstd1 && rm -rf /var/lib/apt/lists/*
COPY services/neural-guard/neural-guard.bin /usr/local/bin/neural-guard
RUN chmod +x /usr/local/bin/neural-guard
RUN useradd -m -u 1000 sentinel
USER sentinel
CMD ["neural-guard"]
