#!/bin/bash
# V2 / KIL-16 on the VM. Needs `make vm-up` (and one portal approval on a fresh guest, done here by hardware clicks).
#  1. do-nothing baseline: a scripted fake model that cannot do the tasks must score 0/4, so the checks can go red.
#  2. oracle: for each task, setup, apply the task's `solve` command, then its `check` must pass (checks can go green).
# No real model is involved; point `kilat eval` at one with KILAT_BASE_URL/KILAT_MODEL to score it for real.
set -u
cd "$(dirname "$0")"
V=./vm.sh
D=${KILAT_VM_DIR:-$HOME/.local/share/kilat-vm}
G() { $V ssh ". /tmp/env.sh; $*"; }
scp -q -i "$D/id_ed25519" -P 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
  ../target/debug/kilat vm_setup.sh atspi.py press.py suite-apps.json kilat@127.0.0.1:/tmp/ || exit 1
$V ssh 'cat > /tmp/env.sh' <<'EOT'
export XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus WAYLAND_DISPLAY=wayland-0 XDG_STATE_HOME=/tmp/state
EOT
G 'gsettings set org.gnome.desktop.interface toolkit-accessibility true; chmod +x /tmp/kilat /tmp/*.sh /tmp/*.py'
if ! G 'test -f ~/.config/kilat/portal-token'; then
  G '(nohup /tmp/kilat probe --out /tmp/c0.jpg >/tmp/probe.log 2>&1 &); sleep 6'
  $V click 923 323; sleep 1; $V click 960 189; sleep 4
  G 'test -f ~/.config/kilat/portal-token' || { echo "portal approval failed" >&2; exit 1; }
fi
python3 fake_model.py 8099 >/tmp/vm-fake-model.log 2>&1 & FAKE=$!
trap 'kill $FAKE 2>/dev/null' EXIT
sleep 1
echo "== baseline: fake model, expect 0/4"
G '/tmp/kilat eval /tmp/suite-apps.json --base-url http://10.0.2.2:8099/v1 --model fake --no-tools --max-steps 2 --target 0.0' 2>&1 | tail -8
echo "== oracle: solve + check, expect 4/4"
fail=0
for id in $(python3 -c "import json;print(*[t['id'] for t in json.load(open('suite-apps.json'))])"); do
  setup=$(python3 -c "import json,sys;print([t for t in json.load(open('suite-apps.json')) if t['id']=='$id'][0]['setup'])")
  solve=$(python3 -c "import json,sys;print([t for t in json.load(open('suite-apps.json')) if t['id']=='$id'][0]['solve'])")
  check=$(python3 -c "import json,sys;print([t for t in json.load(open('suite-apps.json')) if t['id']=='$id'][0]['check'])")
  G "$setup" && G "$check" && { echo "$id: check is already true before solving"; fail=1; continue; }
  G "$solve" && G "$check" && echo "$id: ok" || { echo "$id: FAIL"; fail=1; }
done
exit $fail
