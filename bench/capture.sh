#!/bin/bash
# Apache-2.0
# Capture the benchmark set: one screenshot plus AT-SPI ground truth per scenario in bench/scenarios.txt, from the KVM guest on
# Xorg (the window origin comes from the X server; AT-SPI screen coordinates are 0,0 for GTK4 apps). Output: $KILAT_BENCH_DIR/data/NAME.png and NAME.truth.json.
# Usage: bench/capture.sh [WIDTHxHEIGHT]   (default 1920x1080; the guest keeps its own size if it has no such mode)
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DIR=${KILAT_BENCH_DIR:-$HOME/.local/share/kilat-bench}/data
RES=${1:-1920x1080}
VM=$ROOT/testenv/vm.sh
mkdir -p "$DIR"
$VM up >/dev/null
$VM xorg >/dev/null
$VM sh "xrandr --output Virtual-1 --mode $RES 2>/dev/null || { cvt ${RES%x*} ${RES#*x} | sed -n 2p | sed 's/Modeline //' | xargs xrandr --newmode 2>/dev/null; xrandr --addmode Virtual-1 $RES; xrandr --output Virtual-1 --mode $RES; }" || echo "warning: could not set $RES, using the guest's size" >&2
sleep 2
ok=0
while IFS='|' read -r name setup app extra; do
  name=$(echo "$name" | xargs); [ -z "$name" ] || [[ $name == \#* ]] && continue
  setup=$(echo "$setup" | xargs); app=$(echo "$app" | xargs); extra=$(echo "$extra" | xargs)
  echo "capture $name" >&2
  $VM sh "/tmp/vm_setup.sh $setup; ${extra:-true}; /tmp/atspi_extents.py $app" >"$DIR/$name.jsonl" </dev/null || true
  $VM sh "/tmp/xframes.sh" >"$DIR/$name.frames" </dev/null || true
  $VM shot "$DIR/$name.png"
  if python3 "$ROOT/bench/truth.py" "$DIR/$name.jsonl" "$DIR/$name.frames" "$DIR/$name.png" "$DIR/$name.truth.json"; then ok=$((ok+1)); else echo "  no usable ground truth for $name, dropped" >&2; rm -f "$DIR/$name.png"; fi
done <"$ROOT/bench/scenarios.txt"
echo "$ok scenarios captured in $DIR" >&2
