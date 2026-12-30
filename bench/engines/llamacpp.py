# Apache-2.0
"""Times a small VLM through llama.cpp's multimodal CLI on one screenshot. Timing only: nothing is scored. Wall time includes about 35 s of model load per call on the D0 box, so read it for relative cost and use the CLI log's "mtmd batch encoding done" line for the image encode.
KILAT_LLAMA_BIN=path/to/llama-mtmd-cli  KILAT_BENCH_MODEL=model.gguf  KILAT_BENCH_MMPROJ=mmproj.gguf  KILAT_BENCH_TOKENS=256"""
import os
import subprocess


class Engine:
    def __init__(self, threads):
        self.threads = threads
        self.cmd = [os.environ["KILAT_LLAMA_BIN"], "-m", os.environ["KILAT_BENCH_MODEL"], "--mmproj", os.environ["KILAT_BENCH_MMPROJ"],
                    "-t", str(threads), "-n", os.environ.get("KILAT_BENCH_TOKENS", "256"), "--temp", "0"]

    def run(self, png):
        p = subprocess.run(self.cmd + ["--image", png, "-p", "List the clickable UI elements as: label, x, y."],
                           capture_output=True, text=True, check=True)
        return {"boxes": None, "texts": []}
