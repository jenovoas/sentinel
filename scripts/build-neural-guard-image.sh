#!/usr/bin/env bash
set -euo pipefail

readonly REPO_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
readonly IMAGE=${1:-sentinel-neural-guard:latest}

command -v cargo >/dev/null || { echo "cargo is required to build neural-guard" >&2; exit 1; }
command -v docker >/dev/null || { echo "docker is required to build neural-guard" >&2; exit 1; }

cargo build --locked --release --manifest-path "$REPO_DIR/Cargo.toml" \
    --package neural-guard --bin neural-guard
install -m 0755 "$REPO_DIR/target/release/neural-guard" \
    "$REPO_DIR/services/neural-guard/neural-guard.bin"

docker build --file "$REPO_DIR/services/neural-guard/Dockerfile" \
    --tag "$IMAGE" "$REPO_DIR"
echo "Built $IMAGE from the current source tree."
