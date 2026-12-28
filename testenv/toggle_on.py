#!/usr/bin/python3
"""Exit 0 if the Allow Remote Interaction switch in the portal dialog is on (blue knob track), else 1.
Reads a PNG from shot.py. Usage: toggle_on.py shot.png"""
import sys
import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf
pb = GdkPixbuf.Pixbuf.new_from_file(sys.argv[1])
px = pb.get_pixels(); n = pb.get_n_channels(); rs = pb.get_rowstride()
x, y = 880, 323  # left part of the switch track on the settled dialog
r, g, b = px[y * rs + x * n: y * rs + x * n + 3]
sys.exit(0 if b > 180 and r < 90 else 1)
