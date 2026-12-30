# Apache-2.0
"""Turn an atspi_extents.py dump (JSON lines) and an xframes.sh listing into ground truth for a screenshot:
truth.py DUMP.jsonl FRAMES.txt PNG OUT.json. AT-SPI screen coordinates are 0,0 for GTK4 apps even on Xorg, so each box is its
window-relative extent plus the window's origin, found by matching the app's frame size to an X toplevel (Xorg session only).
Window extents run about 4 px off for GTK4 (PS0), which an IoU of 0.5 tolerates for all but the smallest elements."""
import json
import struct
import sys

INTERACTIVE = {"push button", "toggle button", "menu item", "check menu item", "radio menu item", "link", "entry",
               "text", "password text", "check box", "radio button", "combo box", "page tab", "spin button",
               "slider", "list item", "tree item", "table cell", "menu", "tool bar button"}
TEXTY = {"label", "static", "heading", "paragraph", "title bar", "table column header"}  # text drawn on screen


def png_size(path):
    with open(path, "rb") as f:
        head = f.read(24)
    return struct.unpack(">II", head[16:24])


def origin(lines, frames):
    """Screen position of the app's top-level frame, from X toplevels given as (id, x, y, w, h, left, right, top, bottom)."""
    frame = next((e for e in lines if e["role"] == "frame" and e.get("window") and None not in e["window"]), None)
    if not frame:
        return None
    sx, sy = (frame.get("screen") or [0, 0])[:2]
    if (sx, sy) != (0, 0):  # toolkits that do report real screen coordinates (Firefox here): trust them
        return sx - frame["window"][0], sy - frame["window"][1]
    fw, fh = frame["window"][2:]
    for _id, x, y, w, h, l, r, t, b in frames:
        if abs(w - l - r - fw) <= 1 and abs(h - t - b - fh) <= 1:
            return x + l, y + t
    return None


def build(lines, size, org):
    w, h = size
    out = []
    for e in lines:
        if not e.get("showing") or not e.get("window") or None in e["window"]:
            continue
        x, y, bw, bh = e["window"]
        x, y = x + org[0], y + org[1]
        role = e["role"]
        if role not in INTERACTIVE | TEXTY or bw < 4 or bh < 4 or x < 0 or y < 0 or x + bw > w or y + bh > h:
            continue
        out.append({"role": role, "name": e.get("name") or "", "box": [x, y, bw, bh], "interactive": role in INTERACTIVE})
    return {"w": w, "h": h, "elements": out}


if __name__ == "__main__":
    dump, frames, png, dest = sys.argv[1:5]
    lines = [json.loads(l) for l in open(dump) if l.strip()]
    org = origin(lines, [(f[0], *map(int, f[1:])) for f in (l.split() for l in open(frames)) if len(f) == 9])
    if org is None:
        sys.exit(f"{dest}: no X window matches the app's frame size")
    truth = build(lines, png_size(png), org)
    json.dump(truth, open(dest, "w"))
    n = len(truth["elements"])
    print(f"{dest}: {n} elements ({sum(e['interactive'] for e in truth['elements'])} interactive)")
    sys.exit(0 if n else 1)
