#!/bin/bash
# `kilat eval` end to end: the two-task suite against the scripted fake model. Both tasks must pass.
. /tmp/session.env
rm -f ~/.config/kilat/portal-token
export XDG_STATE_HOME=/tmp/state
/testenv/textsink.py >/tmp/sink.log 2>&1 &
/testenv/fake_model.py 8099 >/tmp/model.log 2>&1 &
sleep 4
(kilat probe --out /tmp/c0.jpg >/tmp/c0.log 2>&1 &)
/testenv/approve.sh 12
sleep 4
kilat settings acknowledge
kilat eval /testenv/suite.json --base-url http://127.0.0.1:8099/v1 --model fake --no-tools --max-steps 8 --target 1.0 2>/tmp/err.txt
rc=$?
tail -5 /tmp/err.txt
exit $rc
