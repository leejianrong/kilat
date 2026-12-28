#!/bin/bash
# Regression check for typing: 5 runs, each types a 40-char string into the sink and compares what arrived.
# Run inside the test container. Exits non-zero on any mismatch.
. /tmp/session.env
rm -f /tmp/sink.txt ~/.config/kilat/portal-token
/testenv/textsink.py >/tmp/sink.log 2>&1 &
sleep 4
# First run also goes through consent.
(kilat probe --out /tmp/c0.jpg >/tmp/c0.log 2>&1 &)
/testenv/approve.sh 12
sleep 4
fail=0
for i in 1 2 3 4 5; do
  rm -f /tmp/sink.txt; touch /tmp/sink.txt
  /testenv/press.py 0xff0d >/dev/null 2>&1 || true   # no-op placeholder to keep session timings similar
  want="run${i} The quick brown fox jumps 0123456789"
  want=${want:0:40}
  # clear previous text: select all and delete through Mutter's keyboard, then type with kilat
  /testenv/press.py 0xffe3 >/dev/null 2>&1 || true
  kilat probe --out /tmp/c$i.jpg --act 640 400 "$want" >/dev/null 2>&1
  sleep 1
  got=$(tr -d '\n' < /tmp/sink.txt)
  if [[ "$got" == *"$want"* ]]; then echo "run $i ok"; else echo "run $i FAIL: want '$want' got '$got'"; fail=1; fi
done
exit $fail
