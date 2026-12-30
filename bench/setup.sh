#!/bin/bash
# Apache-2.0
# User-level Python environment for the engines (uv, no sudo). Downloads PyPI packages only, never model weights.
set -euo pipefail
D=${KILAT_BENCH_DIR:-$HOME/.local/share/kilat-bench}
mkdir -p "$D"
[ -d "$D/venv" ] || uv venv -q --python 3.12 "$D/venv"
uv pip install -q --python "$D/venv/bin/python" -r "$(dirname "$0")/requirements.txt"
echo "ready: $D/venv (weights are separate: bench/fetch.sh URL)"
