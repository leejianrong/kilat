#!/bin/bash
# Apache-2.0
# Download one model file into $KILAT_BENCH_DIR/models and print its sha256 (record it in the results doc).
# Read the model card's licence first; this script does not judge it. Usage: bench/fetch.sh URL [FILENAME]
set -euo pipefail
D=${KILAT_BENCH_DIR:-$HOME/.local/share/kilat-bench}/models
mkdir -p "$D"
f=${2:-$(basename "${1%%\?*}")}
[ -f "$D/$f" ] || curl -fL --progress-bar -o "$D/$f.part" "$1" && mv -n "$D/$f.part" "$D/$f" 2>/dev/null || true
echo "$D/$f  $(du -h "$D/$f" | cut -f1)  sha256 $(sha256sum "$D/$f" | cut -d' ' -f1)"
