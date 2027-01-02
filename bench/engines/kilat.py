# Apache-2.0
"""Kilat's own OCR (`kilat perceive --ocr`, PP-OCR on ONNX Runtime in Rust). Build first: `make build` or
`cargo build --release -p kilat`; KILAT_BIN points at a binary (default target/release/kilat). Latency is the binary's
own read time, so the model load and process start are left out, as for the Python engines."""
import json
import os
import re
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


class Engine:
    def __init__(self, threads):
        self.bin = os.environ.get("KILAT_BIN", os.path.join(ROOT, "target/release/kilat"))
        self.threads = threads

    def run(self, png):
        p = subprocess.run([self.bin, "perceive", "--ocr", "--json", "--threads", str(self.threads), png],
                           capture_output=True, text=True, check=True)
        ms = int(re.search(r"read_ms=(\d+)", p.stderr).group(1))
        return {"boxes": [], "texts": [json.loads(l)["text"] for l in p.stdout.splitlines()], "ms": ms}
