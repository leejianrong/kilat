#!/usr/bin/env python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Make an mp4 from one kilat session folder: each saved screenshot for 2 s with the step and the model's stated intent on a bar.

usage: session_video.py dist/haiku/<stamp>/sessions/<id> out.mp4     (needs ffmpeg with drawtext; no VM needed)
"""
import json, subprocess, sys, tempfile
from pathlib import Path

ses, out = Path(sys.argv[1]), Path(sys.argv[2])
intent = {}
for line in (ses / "trace.jsonl").read_text().splitlines():
    e = json.loads(line)
    if e.get("kind") == "decided":
        try:
            intent[e["step"]] = json.loads(e["raw"]).get("intent", "")
        except ValueError:
            intent[e["step"]] = ""
frames = sorted(ses.glob("step-*.jpg"), key=lambda p: int(p.stem.split("-")[1]))
with tempfile.TemporaryDirectory() as tmp:
    clips = []
    for f in frames:
        n = f.stem.split("-")[1]
        text = Path(tmp, f"t{n}.txt")
        text.write_text(f"step {n}: {intent.get(n) or 'final screen'}"[:110])
        clip = Path(tmp, f"c{n}.mp4")
        vf = f"scale=1280:-2,drawbox=y=ih-44:w=iw:h=44:color=black@0.7:t=fill,drawtext=textfile={text}:fontcolor=white:fontsize=22:x=16:y=h-34"
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-loop", "1", "-t", "2", "-i", str(f), "-vf", vf + ",format=yuv420p",
                        "-r", "10", str(clip)], check=True)
        clips.append(clip)
    lst = Path(tmp, "list.txt")
    lst.write_text("".join(f"file '{c}'\n" for c in clips))
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", str(lst), "-c", "copy", str(out)], check=True)
print(out, len(frames), "frames")
