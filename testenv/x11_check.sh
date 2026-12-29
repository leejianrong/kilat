#!/bin/bash
# V5 / KIL-33 in the X11 container (Xvfb + openbox): kilat picks the X11 backend, finds the sink window by click and
# types into it, 5 times, then once more through the daemon with a scripted model. No consent dialog exists on X11, so the first run is as silent as the rest.
. /tmp/session.env
rm -f /tmp/sink.txt
/testenv/textsink.py >/tmp/sink.log 2>&1 &
sleep 4
fail=0
for i in 1 2 3 4 5; do
  rm -f /tmp/sink.txt; touch /tmp/sink.txt
  want="run${i} The quick brown fox jumps 0123456789 ÄÖ"
  kilat probe --out /tmp/c$i.jpg --act 400 300 "$want" >/tmp/probe$i.log 2>&1
  sleep 1
  got=$(tr -d '\n' < /tmp/sink.txt)
  if [[ "$got" == *"$want"* ]]; then echo "run $i ok"; else echo "run $i FAIL: want '$want' got '$got'"; cat /tmp/probe$i.log; fail=1; fi
done
# The same through the daemon: `kilat run` autostarts it, a scripted fake model clicks the sink and types.
export XDG_STATE_HOME=/tmp/state
/testenv/fake_model.py 8099 >/tmp/model.log 2>&1 &
sleep 1
kilat settings acknowledge
touch /tmp/sink.txt
kilat run --base-url http://127.0.0.1:8099/v1 --model fake --no-tools --max-steps 6 'type "kilat was here"' >/tmp/out.txt 2>/tmp/err.txt
rc=$?
sleep 1
got=$(tr -d '\n' < /tmp/sink.txt)
if [[ $rc -eq 0 && "$got" == *"kilat was here"* ]]; then echo "daemon run ok"; else echo "daemon run FAIL: rc=$rc sink='$got'"; cat /tmp/err.txt; fail=1; fi
exit $fail
