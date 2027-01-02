# Apache-2.0
"""Kilat's own OCR (`kilat perceive --ocr`, PP-OCR on ONNX Runtime in Rust); KILAT_BENCH_DETECT=1 runs the
`--detect` icon detector instead and returns boxes. Build first: `make build` or
`cargo build --release -p kilat`; KILAT_BIN points at a binary (default target/release/kilat). Latency is the binary's
own read time, so the model load and process start are left out, as for the Python engines."""
import json
import os
import re
import subprocess
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


class Engine:
    def __init__(self, threads):
        self.bin = os.environ.get("KILAT_BIN", os.path.join(ROOT, "target/release/kilat"))
        self.threads = threads
        self.out = os.path.join(tempfile.mkdtemp(), "annotated.png")

    def run(self, png):
        src = "--detect" if os.environ.get("KILAT_BENCH_DETECT") else "--ocr"
        p = subprocess.run([self.bin, "perceive", src, "--json", "--threads", str(self.threads), "--out", self.out, png],
                           capture_output=True, text=True, check=True)
        rows = [json.loads(l) for l in p.stdout.splitlines()]
        ms = int(re.search(r"read_ms=(\d+)", p.stderr).group(1))
        return {"boxes": [r["box"] for r in rows if "box" in r], "texts": [r["text"] for r in rows if "text" in r], "ms": ms}
