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
# Nothing starts until the privacy notice is accepted (no terminal here, so it must be accepted on purpose).
kilat run --base-url http://127.0.0.1:8099/v1 --model fake --no-tools "delete: type \"zzz\"" </dev/null 2>/tmp/err.txt
if [ $? -ne 0 ] && grep -q "kilat settings acknowledge" /tmp/err.txt && [ ! -s /tmp/sink.txt ]; then echo "refused until the notice is accepted"; else echo "FAIL: ran before the privacy notice was accepted"; fail=1; fi
kilat settings acknowledge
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
# Stop: a run stuck waiting on a slow model ends within a second of `kilat stop`, with exit 2.
kilat run --base-url http://127.0.0.1:8099/v1 --model fake --no-tools "slow: type \"x\"" 2>/tmp/err.txt &
runpid=$!
sleep 4
kilat run --base-url http://127.0.0.1:8099/v1 --model fake --no-tools "second" 2>&1 | grep -q "another kilat run is active" \
  && echo "second run refused" || { echo "FAIL: second run not refused"; fail=1; }
t0=$(date +%s%N)
kilat stop 2>/dev/null
wait $runpid; rc=$?
ms=$(( ($(date +%s%N) - t0) / 1000000 ))
[[ $rc -eq 2 && $ms -lt 1000 ]] && echo "stop: exit 2 in ${ms} ms" || { echo "FAIL: stop rc=$rc after ${ms} ms"; fail=1; }
kilat stop 2>/dev/null && { echo "FAIL: stop with nothing running succeeded"; fail=1; } || echo "stop with no run: refused"
# Closing the client mid-run leaves the session running in the daemon, and `kilat stop` still ends it.
kilat run --base-url http://127.0.0.1:8099/v1 --model fake --no-tools "slow: type \"y\"" 2>/dev/null &
runpid=$!
sleep 4
kill -9 $runpid; wait $runpid 2>/dev/null
kilat stop 2>/tmp/err.txt && grep -q "stop sent" /tmp/err.txt && echo "client killed: session kept, then stopped" || { echo "FAIL: session not kept after the client died"; fail=1; }
# Shortcut install writes the right GNOME settings (a throwaway keyfile backend, not the session's dconf).
GSETTINGS_BACKEND=keyfile kilat install-shortcut 2>/dev/null
cmd=$(GSETTINGS_BACKEND=keyfile gsettings get org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/kilat-stop/ command)
[[ "$cmd" == *"kilat stop"* ]] && echo "shortcut: command written" || { echo "FAIL: shortcut not written ($cmd)"; fail=1; }
exit $fail
