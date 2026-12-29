#!/bin/bash
# V8 / KIL-52: a drag from A to B reaches a real GTK app as a press at A, motion, and a release at B.
# Run inside either test container (GNOME Wayland or the X11 one). First run on Wayland goes through consent.
. /tmp/session.env
rm -f /tmp/drag.txt ~/.config/kilat/portal-token
/testenv/dragsink.py >/tmp/dragsink.log 2>&1 &
sleep 5
if [ -x /testenv/approve.sh ] && [ "${XDG_SESSION_TYPE:-}" = wayland ]; then
  (kilat probe --out /tmp/c0.jpg >/tmp/c0.log 2>&1 &)
  /testenv/approve.sh 12
  sleep 4
fi
kilat probe --out /tmp/d.jpg --drag 200 150 900 600 >/tmp/probe.log 2>&1
sleep 1
cat /tmp/probe.log | tail -2; cat /tmp/drag.txt 2>/dev/null
p=$(grep press /tmp/drag.txt); r=$(grep release /tmp/drag.txt); m=$(awk '/moves/{print $2}' /tmp/drag.txt)
if [ "$p" = "press 200 150" ] && [ "$r" = "release 900 600" ] && [ "${m:-0}" -ge 4 ]; then echo "drag ok"; else echo "drag FAIL"; exit 1; fi
