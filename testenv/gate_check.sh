#!/bin/bash
# The confirmation gate end to end: a "delete" task types into the sink only after a yes on stdin.
# Run inside the test container. Exits non-zero on any mismatch.
. /tmp/session.env
rm -f /tmp/sink.txt ~/.config/kilat/portal-token
export XDG_STATE_HOME=/tmp/state
/testenv/textsink.py >/tmp/sink.log 2>&1 &
/testenv/fake_model.py 8099 >/tmp/model.log 2>&1 &
sleep 4
(kilat probe --out /tmp/c0.jpg >/tmp/c0.log 2>&1 &)
/testenv/approve.sh 12
sleep 4
run() { kilat run --base-url http://127.0.0.1:8099/v1 --model fake --no-tools --confirm-timeout 3 "delete: type \"$1\"" 2>/tmp/err.txt; }
fail=0
touch /tmp/sink.reset; sleep 1
echo n | run denied; sleep 1
grep -q "held:" /tmp/err.txt || { echo "FAIL: nothing was held"; fail=1; }
[[ -z "$(cat /tmp/sink.txt)" ]] && echo "denied: sink untouched" || { echo "FAIL: typed after a no"; fail=1; }
touch /tmp/sink.reset; sleep 1
run silent </dev/null; sleep 1   # no answer counts as a no
[[ -z "$(cat /tmp/sink.txt)" ]] && echo "no answer: sink untouched" || { echo "FAIL: typed with no answer"; fail=1; }
touch /tmp/sink.reset; sleep 1
echo y | run allowed; rc=$?; sleep 1
grep -q allowed /tmp/sink.txt && [[ $rc -eq 0 ]] && echo "yes: typed" || { echo "FAIL: not typed after a yes (rc=$rc)"; fail=1; }
exit $fail
