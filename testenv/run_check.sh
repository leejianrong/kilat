#!/bin/bash
# `kilat run` end to end against the real backend, with a scripted fake model: it must click the text sink and type.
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
kilat settings acknowledge
touch /tmp/sink.txt
kilat run --base-url http://127.0.0.1:8099/v1 --model fake --no-tools --max-steps 6 'type "kilat was here"' >/tmp/out.txt 2>/tmp/err.txt
rc=$?
sleep 1
got=$(tr -d '\n' < /tmp/sink.txt)
lines=$(cat /tmp/state/kilat/sessions/*/trace.jsonl | wc -l)
cat /tmp/err.txt
last=$(tail -1 /tmp/state/kilat/sessions/*/trace.jsonl)
usage_ok=0; [[ "$last" == *'"prompt_tokens":4000'* && "$last" == *'"completion_tokens":40'* && "$last" == *'"requests":4'* ]] && usage_ok=1
if [[ $usage_ok -eq 1 && $rc -eq 0 && "$got" == *"kilat was here"* && $lines -eq 9 && $(ls /tmp/state/kilat/sessions/*/step-*.jpg | wc -l) -eq 3 ]]; then echo "run ok"; else echo "run FAIL: rc=$rc sink='$got' trace_lines=$lines"; exit 1; fi
