#!/bin/bash
# V2 / KIL-16 on the VM. Needs `make vm-up` after a `make vm-snapshot` (the snapshot holds the portal approval).
# On the Xorg session (`vm.sh xorg` first) there is no portal and no approval step.
#  1. do-nothing baseline: a scripted fake model that cannot do the tasks must score 0/4, so the checks can go red.
#  2. oracle: for each task, setup, apply the task's `solve` command, then its `check` must pass (checks can go green).
# No real model is involved; point `kilat eval` at one with KILAT_BASE_URL/KILAT_MODEL to score it for real.
set -u
SUITE=${SUITE:-suite-apps}
cd "$(dirname "$0")"
V=./vm.sh
G() { $V sh "$*"; }
G "pkill -x kilat; sleep 1; true" # a daemon from an earlier run holds /tmp/kilat open
$V stage || exit 1
G 'test "$XDG_SESSION_TYPE" = x11 || test -f ~/.config/kilat/portal-token' || { echo "no portal approval in this guest: run make vm-snapshot" >&2; exit 1; }
python3 fake_model.py 8099 >/tmp/vm-fake-model.log 2>&1 & FAKE=$!
trap 'kill $FAKE 2>/dev/null' EXIT
sleep 1
G '/tmp/kilat settings acknowledge'
[ -n "${ONLY:-}" ] || { # ONLY="x4 h7" (id prefixes) runs just those oracles (the baseline needs the whole suite)
echo "== baseline: fake model, expect 0 passes"
G "/tmp/kilat eval /tmp/$SUITE.json --base-url http://10.0.2.2:8099/v1 --model fake --no-tools --max-steps 2 --target 0.0" 2>&1 | tail -8
}
echo "== oracle: solve + check, every task ok"
fail=0
for id in $(python3 -c "import json;print(*[t['id'] for t in json.load(open('$SUITE.json'))])"); do
  if [ -n "${ONLY:-}" ]; then m=0; for w in $ONLY; do [[ $id == $w* ]] && m=1; done; [ $m = 1 ] || continue; fi
  setup=$(python3 -c "import json,sys;print([t for t in json.load(open('$SUITE.json')) if t['id']=='$id'][0]['setup'])")
  solve=$(python3 -c "import json,sys;print([t for t in json.load(open('$SUITE.json')) if t['id']=='$id'][0]['solve'])")
  check=$(python3 -c "import json,sys;print([t for t in json.load(open('$SUITE.json')) if t['id']=='$id'][0]['check'])")
  # what a model that did the task right would have left behind: the held actions approved, and its final answer
  outcome=$(python3 -c "import json,shlex;t=[t for t in json.load(open('$SUITE.json')) if t['id']=='$id'][0];d={'KILAT_HALT':'done','KILAT_HELD':'1','KILAT_APPROVED':'1','KILAT_SUMMARY':t.get('answer','')};d.update(t.get('outcome',{}));print(' '.join(k+'='+shlex.quote(v) for k,v in d.items()))")
  G "$setup" && G "$check" && { echo "$id: check is already true before solving"; fail=1; continue; }
  G "$solve" && G "$outcome $check" && echo "$id: ok" || { echo "$id: FAIL"; fail=1; }
done
exit $fail
