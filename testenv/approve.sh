#!/bin/bash
# Approve the portal consent dialog in the headless session: switch on "Allow Remote Interaction" (verified by
# pixel, retried because GTK ignores some early clicks), then press Share. Run while a kilat probe is waiting.
. /tmp/session.env
sleep "${1:-6}"
for attempt in 1 2 3 4 5 6; do
  /testenv/click.py 897 323
  sleep 1
  /testenv/shot.py /tmp/approve.png && /testenv/toggle_on.py /tmp/approve.png && break
  sleep 2
done
/testenv/toggle_on.py /tmp/approve.png || { echo "approve: could not switch on Allow Remote Interaction" >&2; exit 1; }
/testenv/click.py 922 189
