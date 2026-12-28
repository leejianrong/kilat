#!/usr/bin/python3
# Apache-2.0
"""Print the text of every accessible text/label/entry widget of an app, one per line, for eval checks.
Usage: atspi.py APP_NAME   (run in the guest session, toolkit-accessibility on)"""
import sys
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

def walk(node, out):
    try:
        if node.get_role_name() in ("push button", "toggle button", "menu item"):
            return  # button captions are not content
        if node.get_role_name() in ("text", "label", "entry", "static", "editbar", "paragraph"):
            t = Atspi.Text.get_text(node, 0, -1) if node.get_text_iface() else node.get_name()
            if t: out.append(t)
        for i in range(node.get_child_count()):
            walk(node.get_child_at_index(i), out)
    except Exception:
        pass

desk, lines = Atspi.get_desktop(0), []
for i in range(desk.get_child_count()):
    app = desk.get_child_at_index(i)
    if app.get_name() == sys.argv[1]:
        walk(app, lines)
print("\n".join(lines))
