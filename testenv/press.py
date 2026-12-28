#!/usr/bin/python3
"""Test-harness helper: press keys in the headless session via Mutter's own RemoteDesktop D-Bus API
(no portal, no consent). Used only to approve the portal consent dialog during tests.
Usage: press.py KEYSYM [KEYSYM ...]   e.g. press.py 0xff0d"""
import sys, time
from gi.repository import Gio, GLib

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def call(path, iface, method, args=None, sig=None):
    return bus.call_sync("org.gnome.Mutter.RemoteDesktop", path, iface, method, args, None,
                         Gio.DBusCallFlags.NONE, 5000, None)
path = call("/org/gnome/Mutter/RemoteDesktop", "org.gnome.Mutter.RemoteDesktop", "CreateSession").unpack()[0]
S = "org.gnome.Mutter.RemoteDesktop.Session"
call(path, S, "Start")
for k in sys.argv[1:]:
    for pressed in (True, False):
        call(path, S, "NotifyKeyboardKeysym", GLib.Variant("(ub)", (int(k, 0), pressed)))
    time.sleep(0.4)
call(path, S, "Stop")
