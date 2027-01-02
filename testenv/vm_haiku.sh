#!/bin/bash
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
# First cut before any paid model: run kilat end to end in the VM with Claude Haiku as the model, through semula.
#   testenv/vm_haiku.sh "h7 x4"        task-id prefixes; SUITE=suite-hard (default) MAX_STEPS=30 SEMULA_DIR=~/projects/abang-ai/semula
#   TEXT_ONLY=1 testenv/vm_haiku.sh "h5 x1"   Haiku gets no image: kilat lists the screen as text (`kilat eval --text-only`) and the
#                                     notes say what the text lacked
# Starts semula (from a checkout, with uv) in record mode with its answerer hook on: each parked model call runs one fresh
# `claude -p --model haiku` (testenv/haiku_answer.py), so nothing is carried between calls and no one has to answer by hand.
# Then runs `kilat eval --only ...` in the VM against it. Everything lands in dist/haiku/<stamp>/: eval.log, results.json,
# sessions/ (trace and frames), report-*.html, haiku-notes.md (Haiku's notes on rough spots) and recording/ (a semula export that
# replays the run with no model). The VM is shut down at the end. Uses the Claude subscription, not OpenRouter credit.
set -uo pipefail
cd "$(dirname "$0")"
TASKS=${1:?usage: vm_haiku.sh "h7 x4"}
SUITE=${SUITE:-suite-hard} MAX_STEPS=${MAX_STEPS:-30} PORT=${SEMULA_PORT:-8092}
SEMULA_DIR=${SEMULA_DIR:-$HOME/projects/abang-ai/semula} V=./vm.sh
make -C .. build >/dev/null || exit 1 # the guest gets target/debug/kilat: a stale build hides what you just changed
OUT=$(cd .. && pwd)/dist/haiku/$(date +%Y%m%d-%H%M%S)
mkdir -p "$OUT/recording" "$OUT/sessions" "$OUT/semula-data"
S() { (cd "$SEMULA_DIR" && uv run --quiet semula --url "http://127.0.0.1:$PORT" "$@"); }

[ -n "${TEXT_ONLY:-}" ] && export HAIKU_NO_IMAGE=1 || export HAIKU_NO_IMAGE=
export SEMULA_MODE=record SEMULA_PORT=$PORT SEMULA_DATA_DIR=$OUT/semula-data HAIKU_NOTES=$OUT/haiku-notes.md HAIKU_USAGE=$OUT/haiku-usage.jsonl HAIKU_SEMULA_URL=http://127.0.0.1:$PORT
export SEMULA_ANSWERER_COMMAND="[\"python3\",\"$PWD/haiku_answer.py\"]" SEMULA_ANSWERER_ENV=HAIKU_NOTES,HAIKU_USAGE,HAIKU_SEMULA_URL,HAIKU_NO_IMAGE SEMULA_ANSWERER_CONCURRENCY=1
setsid bash -c "cd '$SEMULA_DIR' && exec uv run --quiet semula serve" > "$OUT/semula.log" 2>&1 &
SERVER=$!
trap 'kill $SYNC 2>/dev/null; S export default --dir "$OUT/recording" >/dev/null 2>&1; kill -- -$SERVER 2>/dev/null; $V down' EXIT
for _ in $(seq 1 40); do S log >/dev/null 2>&1 && break; sleep 1; done
S project settings default --set '{"mode": "record", "answerer": true, "max_misses": 600}' >/dev/null || exit 1

$V ssh true 2>/dev/null || $V up || exit 1
$V sh 'pkill -x kilat; sleep 1; rm -rf /tmp/state/kilat/sessions; true'
$V stage || exit 1
$V sh '/tmp/kilat settings acknowledge >/dev/null 2>&1; pkill -x kilat; true'
echo "semula answers with Haiku; run dir: $OUT"

./live_sync.sh "$OUT" & SYNC=$!
ONLY=$(echo $TASKS | tr ' ' ',')
# sample the daemon's memory every 3 s (RSS in MB, with the step count from its trace) to see what grows
$V ssh '(while sleep 3; do echo "$(date +%s) $(ps -C kilat -o rss= | sort -n | tail -1)"; done > /tmp/rss.log 2>&1 &) ; true' >/dev/null 2>&1
$V sh "KILAT_BASE_URL=http://10.0.2.2:$PORT/v1 KILAT_MODEL=semula /tmp/kilat eval /tmp/$SUITE.json --only $ONLY --max-steps $MAX_STEPS --max-time 900 --target 0.0 --approve-low-risk --no-tools ${TEXT_ONLY:+--text-only} --json /tmp/results.json" 2>&1 | tee "$OUT/eval.log"
kill $SYNC 2>/dev/null
# a daemon that dies mid-run is usually the guest running out of memory: keep the evidence next to the results
$V ssh 'free -m; (sudo -n dmesg 2>/dev/null || dmesg 2>/dev/null || journalctl -k --no-pager 2>/dev/null) | grep -i -E "out of memory|killed process|oom" | tail -5' > "$OUT/guest-memory.txt" 2>&1
$V ssh 'cat /tmp/rss.log' > "$OUT/guest-rss.log" 2>/dev/null
$V ssh 'cat /tmp/results.json' > "$OUT/results.json" 2>/dev/null
$V ssh 'cd /tmp/state/kilat && tar c sessions' | tar x -C "$OUT" 2>/dev/null
for d in "$OUT"/sessions/*/; do ../target/debug/kilat report "$d" --out "$OUT/report-$(basename "$d").html" >/dev/null 2>&1; done
for d in "$OUT"/sessions/*/; do python3 session_video.py "$d" "$OUT/video-$(basename "$d").mp4" >/dev/null 2>&1; done
python3 - "$OUT/haiku-usage.jsonl" <<'PY'
import json, sys
rows = [json.loads(l) for l in open(sys.argv[1])] if __import__("os").path.exists(sys.argv[1]) else []
t = lambda k: sum(r[k] for r in rows)
print("haiku calls %d: input %d, cache write %d, cache read %d, output %d tokens, about $%.2f list price" % (len(rows), t("input"), t("cache_write"), t("cache_read"), t("output"), t("usd")))
PY
echo "saved in $OUT"
