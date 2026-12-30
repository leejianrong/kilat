#!/usr/bin/python3
# Apache-2.0
"""PS0 spike: dump the AT-SPI elements of one app with their screen and window extents, as JSON lines.
Usage: atspi_extents.py APP_NAME   (run in the guest session, toolkit-accessibility on)"""
import json, sys
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

def ext(node, kind):
    try:
        r = node.get_component_iface().get_extents(kind)
        return [r.x, r.y, r.width, r.height]
    except Exception:
        return None

def walk(node, depth, out):
    try:
        st = node.get_state_set()
        out.append({"role": node.get_role_name(), "name": node.get_name(), "depth": depth,
                    "showing": st.contains(Atspi.StateType.SHOWING),
                    "screen": ext(node, Atspi.CoordType.SCREEN), "window": ext(node, Atspi.CoordType.WINDOW)})
        for i in range(node.get_child_count()):
            walk(node.get_child_at_index(i), depth + 1, out)
    except Exception:
        pass

desk, out = Atspi.get_desktop(0), []
for i in range(desk.get_child_count()):
    app = desk.get_child_at_index(i)
    if app.get_name() == sys.argv[1]:
        walk(app, 0, out)
for o in out:
    print(json.dumps(o))
