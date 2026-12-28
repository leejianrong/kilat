#!/usr/bin/python3
"""Test-harness helper: click at X Y in the headless session via Mutter's own RemoteDesktop +
ScreenCast D-Bus APIs (no portal, no consent). Usage: click.py X Y"""
import sys, time
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
RD, SC = "org.gnome.Mutter.RemoteDesktop", "org.gnome.Mutter.ScreenCast"
def call(name, path, iface, method, args=None):
    return bus.call_sync(name, path, iface, method, args, None, Gio.DBusCallFlags.NONE, 5000, None).unpack()
rd = call(RD, "/org/gnome/Mutter/RemoteDesktop", RD, "CreateSession")[0]
sid = bus.call_sync(RD, rd, "org.freedesktop.DBus.Properties", "Get",
                    GLib.Variant("(ss)", (RD + ".Session", "SessionId")), None, Gio.DBusCallFlags.NONE, 5000, None).unpack()[0]
sc = call(SC, "/org/gnome/Mutter/ScreenCast", SC, "CreateSession",
          GLib.Variant("(a{sv})", ({"remote-desktop-session-id": GLib.Variant("s", sid)},)))[0]
stream = call(SC, sc, SC + ".Session", "RecordMonitor", GLib.Variant("(sa{sv})", ("", {})))[0]
call(RD, rd, RD + ".Session", "Start")
time.sleep(0.5)
x, y = float(sys.argv[1]), float(sys.argv[2])
# GNOME drops the first input event of a fresh RemoteDesktop session; spend it on a harmless key tap.
call(RD, rd, RD + ".Session", "NotifyKeyboardKeysym", GLib.Variant("(ub)", (0xffffff, True)))
call(RD, rd, RD + ".Session", "NotifyKeyboardKeysym", GLib.Variant("(ub)", (0xffffff, False)))
time.sleep(0.3)
for dx in (-30, -15, -5, 0):  # several small moves so the toolkit sees enter and hover before the click
    call(RD, rd, RD + ".Session", "NotifyPointerMotionAbsolute", GLib.Variant("(sdd)", (stream, x + dx, y)))
    time.sleep(0.25)
time.sleep(0.5)
for pressed in (True, False):
    call(RD, rd, RD + ".Session", "NotifyPointerButton", GLib.Variant("(ib)", (0x110, pressed)))
    time.sleep(0.15)
time.sleep(0.3)
call(RD, rd, RD + ".Session", "Stop")
