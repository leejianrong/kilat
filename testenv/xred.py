#!/usr/bin/env -S uv run --quiet --with python-xlib python
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Paints a solid red window over the whole X display ($DISPLAY) and stays up, as a known thing under other windows."""
import time
from Xlib import X, display

d = display.Display()
s = d.screen()
red = s.root.get_attributes().colormap.alloc_color(0xFFFF, 0, 0).pixel
w = s.root.create_window(0, 0, s.width_in_pixels, s.height_in_pixels, 0, s.root_depth, X.InputOutput,
                         background_pixel=red, override_redirect=True)
w.map()
d.sync()
while True:
    time.sleep(60)
