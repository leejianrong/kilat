#!/usr/bin/python3
"""Test sink: a GTK4 window with a text view that mirrors its text to /tmp/sink.txt on every change,
so tests can assert on what kilat typed. Usage: textsink.py"""
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk

def on_activate(app):
    win = Gtk.ApplicationWindow(application=app, title="kilat sink", default_width=700, default_height=400)
    view = Gtk.TextView()
    buf = view.get_buffer()
    def dump(b):
        with open("/tmp/sink.txt", "w") as f:
            f.write(b.get_text(b.get_start_iter(), b.get_end_iter(), False))
    buf.connect("changed", dump)
    dump(buf)
    win.set_child(view)
    win.present()
    view.grab_focus()

app = Gtk.Application(application_id="dev.kilat.Sink")
app.connect("activate", on_activate)
app.run()
