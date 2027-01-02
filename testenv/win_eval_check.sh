#!/bin/bash
# V6 / KIL-40 on the Windows VM (`make win-up` first). Usage: win_eval_check.sh PATH/TO/kilat.exe (its folder's *.dll, the runtime, go along)
#  1. do-nothing baseline: the scripted fake model cannot do the tasks, so it must score 0/4 (checks can go red).
#  2. oracle: for each task, setup, solve (no model), then check must pass (checks can go green).
# Everything runs hidden in the desktop session (vm-win.sh gui). No real model is involved.
set -u
cd "$(dirname "$0")"
V=./vm-win.sh
exe=${1:?usage: win_eval_check.sh PATH/TO/kilat.exe}
$V ssh 'taskkill /f /im kilat.exe /im cua-driver.exe' >/dev/null 2>&1 # a daemon from an earlier run locks the exe
$V push "$exe" C:/cua/ && for d in "$(dirname "$exe")"/*.dll; do $V push "$d" C:/cua/; done && $V push suite-windows.json C:/cua/ && $V push win_suite.ps1 C:/cua/ && $V push win_httpd.ps1 C:/cua/ || exit 1
python3 fake_model.py 8099 >/tmp/win-fake-model.log 2>&1 & FAKE=$!
trap 'kill $FAKE 2>/dev/null' EXIT
sleep 1
ENVS='$env:KILAT_API_KEY="x"; $env:KILAT_CUA_DRIVER="C:\cua\cua-driver.exe"; $env:CUA_TELEMETRY="0"'
echo "== baseline: fake model, expect 0/4"
$V gui "$ENVS; C:\\cua\\kilat.exe settings acknowledge 2>&1 | Out-Null; C:\\cua\\kilat.exe eval C:\\cua\\suite-windows.json --base-url http://10.0.2.2:8099/v1 --model fake --no-tools --max-steps 2 --target 0.0 2>&1 | Out-String" | tail -8
echo "== oracle: setup + solve + check, expect 4/4"
fail=0
for id in $(python3 -c "import json;print(*[t['id'] for t in json.load(open('suite-windows.json'))])"); do
  case $id in calculator) n=calc;; explorer) n=files;; *) n=$id;; esac
  out=$($V gui "\$s='C:\\cua\\win_suite.ps1'; & \$s setup $n; & \$s check $n; 'before=' + \$LASTEXITCODE; & \$s solve $n; & \$s check $n; 'after=' + \$LASTEXITCODE")
  if echo "$out" | grep -q 'before=1' && echo "$out" | grep -q 'after=0'; then echo "$id: ok"; else echo "$id: FAIL"; echo "$out" | tail -4; fail=1; fi
done
exit $fail
