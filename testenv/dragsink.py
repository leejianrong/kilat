#!/usr/bin/python3
"""Test sink for drags: a fullscreen GTK4 window that writes "press X Y", the move count and "release X Y" to
/tmp/drag.txt for the last drag it saw, in window pixels (the window covers the screen, so they are screen pixels)."""
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk

moves = 0

def on_activate(app):
    win = Gtk.ApplicationWindow(application=app, title="kilat drag sink")
    area = Gtk.DrawingArea()
    area.set_hexpand(True); area.set_vexpand(True)
    drag = Gtk.GestureDrag()
    start = [0, 0]
    def begin(g, x, y):
        global moves
        moves = 0; start[:] = [x, y]
    def update(g, dx, dy):
        global moves
        moves += 1
    def end(g, dx, dy):
        with open("/tmp/drag.txt", "w") as f:
            f.write(f"press {round(start[0])} {round(start[1])}\nmoves {moves}\nrelease {round(start[0] + dx)} {round(start[1] + dy)}\n")
    drag.connect("drag-begin", begin); drag.connect("drag-update", update); drag.connect("drag-end", end)
    area.add_controller(drag)
    win.set_child(area)
    win.fullscreen()
    win.present()

app = Gtk.Application(application_id="dev.kilat.DragSink")
app.connect("activate", on_activate)
app.run()
