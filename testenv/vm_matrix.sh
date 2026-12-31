#!/bin/bash
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
# Score several models on the VM app suite in one go (KIL-73): one VM boot, REPEAT passes each, then the run folders are
# copied into docs/eval-runs and its index table is rebuilt. The VM is shut down at the end, also on failure.
#   REPEAT=3 testenv/vm_matrix.sh deepseek/deepseek-v4.1-flash-1214 qwen/qwen4-35b-a3b "qwen/qwen3-vl-30b-a3b-instruct:--relative-coords"
# Each argument is MODEL or MODEL:EXTRA_EVAL_FLAGS. Key from KILAT_API_KEY or `dopbase run kilat/dev` as in vm_eval_live.sh.
set -uo pipefail
cd "$(dirname "$0")"
[ $# -gt 0 ] || { sed -n 5,8p "$0" | cut -c3-; exit 2; }
export REPEAT=${REPEAT:-3}
# Cheap checks first: key valid, models allowed, enough credit left. Nothing is booted or spent if this fails.
KEY_CMD=(bash -c 'printf %s "${KILAT_API_KEY:-$OPENROUTER_API_KEY}"')
[ -n "${KILAT_API_KEY:-}" ] || KEY_CMD=(dopbase run kilat/dev -- "${KEY_CMD[@]}")
"${KEY_CMD[@]}" | python3 preflight.py --repeat "$REPEAT" "$@" || exit 1
trap './vm.sh down' EXIT
fail=0
for spec in "$@"; do
  model=${spec%%:*}; flags=""; [ "$model" = "$spec" ] || flags=${spec#*:}
  KEEP_VM=1 EVAL_FLAGS="$flags" ./vm_eval_live.sh "$model" || fail=1
done
newest=$(ls -dt ../dist/runs/*/ | head -n $# )
for d in $newest; do
  [ -f "$d/eval.log" ] || continue
  dst=../docs/eval-runs/$(basename "$d"); mkdir -p "$dst"
  cp "$d"/eval.log "$d"/usage.txt "$d"/flags.txt "$dst"/ 2>/dev/null
  cp "$d"/results.json "$dst"/ 2>/dev/null
done
python3 eval_index.py ../docs/eval-runs
exit "$fail"
