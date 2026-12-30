#!/bin/bash
# Run kilat in the VM against a pinned semula (container image) as the model: `replay` re-runs testenv/recordings/calculator
# with no answerer; `record` starts a recording server and leaves you to answer (testenv/README, docs/vm-testing.md).
# Needs `make vm-up` (after `make vm-snapshot`) and `make build`.
set -eu
cd "$(dirname "$0")"
IMAGE=ghcr.io/leejianrong/semula:0.9.0
NAME=kilat-semula PORT=${SEMULA_PORT:-8092}
TASK="Use the Calculator to work out 17 times 23."
S() { podman exec "$NAME" semula --url http://127.0.0.1:8080 "$@"; }
serve() { # serve MODE
  podman rm -f "$NAME" >/dev/null 2>&1 || true
  podman run -d --rm --name "$NAME" -e SEMULA_MODE="$1" -p "127.0.0.1:$PORT:8080" -v "$PWD/recordings:/rec:ro,Z" "$IMAGE" >/dev/null
  for _ in $(seq 1 30); do S log >/dev/null 2>&1 && return 0; sleep 1; done
  echo "semula did not start" >&2; exit 1
}
run() { ./vm.sh run "/tmp/kilat settings acknowledge; /tmp/vm_setup.sh calc; KILAT_BASE_URL=http://10.0.2.2:$PORT/v1 KILAT_MODEL=semula /tmp/kilat run --no-tools '$TASK'"; }
case "${1:-}" in
replay)
  serve replay; trap 'podman rm -f "$NAME" >/dev/null 2>&1' EXIT
  S import /rec/calculator >/dev/null
  run
  echo "== misses (none expected)"; S check ;;
record)
  serve record
  echo "semula $IMAGE is recording on 127.0.0.1:$PORT; stop it with: podman rm -f $NAME"
  echo "answer from another shell: podman exec $NAME semula pending | show ID --save-images DIR | answer ID --text JSON"
  run ;;
*) echo "usage: $0 replay|record" >&2; exit 2 ;;
esac
