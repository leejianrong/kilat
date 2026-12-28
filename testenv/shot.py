#!/usr/bin/python3
"""Test-harness helper: PNG screenshot of the headless session via Mutter's ScreenCast D-Bus API
(no portal, no consent) and GStreamer. Usage: shot.py OUT.png"""
import subprocess, sys
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
N = "org.gnome.Mutter.ScreenCast"
def call(path, iface, method, args=None):
    return bus.call_sync(N, path, iface, method, args, None, Gio.DBusCallFlags.NONE, 5000, None).unpack()
loop = GLib.MainLoop(); node = []
session = call("/org/gnome/Mutter/ScreenCast", N, "CreateSession", GLib.Variant("(a{sv})", ({},)))[0]
stream = call(session, N + ".Session", "RecordMonitor", GLib.Variant("(sa{sv})", ("", {"cursor-mode": GLib.Variant("u", 1)})))[0]
def added(conn, sender, path, iface, sig, params, *a):
    node.append(params.unpack()[0]); loop.quit()
bus.signal_subscribe(N, N + ".Stream", "PipeWireStreamAdded", stream, None, Gio.DBusSignalFlags.NONE, added)
call(session, N + ".Session", "Start")
GLib.timeout_add_seconds(5, loop.quit); loop.run()
if not node: sys.exit("no pipewire node from Mutter ScreenCast")
subprocess.run(["gst-launch-1.0", "-q", "pipewiresrc", f"path={node[0]}", "num-buffers=3", "!", "videoconvert",
                "!", "pngenc", "snapshot=true", "!", "filesink", f"location={sys.argv[1]}"], check=True, timeout=20)
call(session, N + ".Session", "Stop")
