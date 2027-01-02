#!/bin/bash
# Score one real model on the VM app suite, with everything observable (KIL-49).
#   testenv/vm_eval_live.sh MODEL [BASE_URL]      key comes from `dopbase run kilat/dev` (OPENROUTER_API_KEY) or KILAT_API_KEY
#   ONLY="h5,x4" runs just the tasks whose id starts with one of those (debug a few without paying for the suite)
#   EVAL_FLAGS="--relative-coords" for models that answer on a 0-1000 grid (Qwen-VL); gate prompts rated none/low are approved
# While it runs: watch the guest desktop on VNC 127.0.0.1:5901, and the per-step log (intent, action, held prompts,
# invalid replies) streams to this terminal and to dist/runs/<stamp>-<model>/eval.log. Afterwards the run directory holds
#   eval.log        step-by-step agent output plus the result table
#   sessions/<id>/  trace.jsonl and the screenshot of every step, as the agent saw it; report-<id>.html next to each
#   shots/          a desktop screenshot every 5 s, and timeline.mp4 made from them
#   results.json    every pass and task (halt, steps, tokens, gate counts); flags.txt the flags used
#   usage.txt       OpenRouter credit used by the run (key stays out of every file)
# The VM is shut down at the end; KEEP_VM=1 leaves it running (do that only between back-to-back runs).
set -uo pipefail
cd "$(dirname "$0")"
MODEL=${1:?usage: vm_eval_live.sh MODEL [BASE_URL]}
REPEAT=${REPEAT:-1} # suite passes in this run (testenv/vm_matrix.sh sets it)
MAX_STEPS=${MAX_STEPS:-15} # per-task step cap; the hard suite needs more
URL=${2:-https://openrouter.ai/api/v1}
make -C .. build >/dev/null || exit 1 # the guest gets target/debug/kilat: a stale build hides what you just changed
OUT=$(cd .. && pwd)/dist/runs/$(date +%Y%m%d-%H%M%S)-${MODEL//\//_}
mkdir -p "$OUT/shots" "$OUT/sessions"
V=./vm.sh
KEY_CMD=(bash -c 'printf %s "${KILAT_API_KEY:-$OPENROUTER_API_KEY}"')
[ -n "${KILAT_API_KEY:-}" ] || KEY_CMD=(dopbase run kilat/dev -- "${KEY_CMD[@]}")
key() { "${KEY_CMD[@]}"; }
credit() { key | { read -r k; printf 'Authorization: Bearer %s\n' "$k" | curl -s -H @- https://openrouter.ai/api/v1/key; } |
  python3 -c "import json,sys;d=json.load(sys.stdin)['data'];print('usage',d['usage'],'remaining',d['limit_remaining'])"; }

$V ssh true 2>/dev/null || VNC=1 $V up || exit 1
$V sh 'pkill -x kilat; sleep 1; rm -rf /tmp/state/kilat/sessions; true' # the old daemon holds /tmp/kilat open
$V stage || exit 1
$V sh '/tmp/kilat settings acknowledge >/dev/null 2>&1; pkill -x kilat; true'
echo "watch the desktop: remmina vnc://127.0.0.1:5901    (run dir: $OUT)"
echo "before: $(credit)" | tee "$OUT/usage.txt"
echo "--approve-low-risk ${EVAL_FLAGS:-}" > "$OUT/flags.txt"

./live_sync.sh "$OUT" & SYNC=$!
( while :; do $V shot "$OUT/shots/$(date +%H%M%S).png" 2>/dev/null; sleep 5; done ) & SHOTS=$!
# The guest holds 6 GB on a shared box: stop it when the run ends (KEEP_VM=1 to keep it for the next run).
trap 'kill $SHOTS $SYNC 2>/dev/null; [ -n "${KEEP_VM:-}" ] || $V down' EXIT

key | $V sh "read -r KILAT_API_KEY; export KILAT_API_KEY KILAT_BASE_URL='$URL' KILAT_MODEL='$MODEL'; /tmp/kilat eval /tmp/${SUITE:-suite-apps}.json --max-steps $MAX_STEPS --target 0.0 --approve-low-risk --repeat $REPEAT ${ONLY:+--only $ONLY} --json /tmp/results.json ${EVAL_FLAGS:-}" 2>&1 | tee "$OUT/eval.log"
rc=${PIPESTATUS[1]}

kill $SHOTS $SYNC 2>/dev/null
echo "after: $(credit)" | tee -a "$OUT/usage.txt"
$V ssh 'cat /tmp/results.json' > "$OUT/results.json" 2>/dev/null
$V ssh 'cd /tmp/state/kilat && tar c sessions' | tar x -C "$OUT" 2>/dev/null
for d in "$OUT"/sessions/*/; do ../target/debug/kilat report "$d" --out "$OUT/report-$(basename "$d").html" >/dev/null 2>&1; done
ls "$OUT"/shots/*.png >/dev/null 2>&1 &&
  ffmpeg -loglevel error -y -framerate 4 -pattern_type glob -i "$OUT/shots/*.png" -vf scale=960:-2 -pix_fmt yuv420p "$OUT/timeline.mp4"
echo "run saved in $OUT (rc=$rc): eval.log, results.json, sessions/, report-*.html, timeline.mp4, usage.txt"
exit "$rc"
