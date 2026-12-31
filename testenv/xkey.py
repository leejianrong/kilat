#!/usr/bin/env -S uv run --quiet --with python-xlib python
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Presses a key chord on the X display ($DISPLAY) with XTEST, like a user at the keyboard. Usage: xkey.py ctrl+alt+Escape"""
import sys
from Xlib import X, XK, display
from Xlib.ext import xtest

d = display.Display()
mods = {"ctrl": "Control_L", "alt": "Alt_L", "shift": "Shift_L", "super": "Super_L"}
codes = [d.keysym_to_keycode(XK.string_to_keysym(mods.get(k.lower(), k))) for k in sys.argv[1].split("+")]
for c in codes:
    xtest.fake_input(d, X.KeyPress, c)
for c in reversed(codes):
    xtest.fake_input(d, X.KeyRelease, c)
d.sync()
