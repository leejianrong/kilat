# Perception benchmarks

Repeatable latency and recall measurements for the screen-reading pieces (OCR, detector, small VLM) on CPU. Plan and
decision rules: `docs/research/perception-layer.md` (D0). Everything lives outside the repo in
`~/.local/share/kilat-bench` (override with `KILAT_BENCH_DIR`): screenshots, venv, model weights, raw results.

```bash
make bench-test                      # unit tests, no setup, seconds
make bench-setup                     # once: Python env with onnxruntime + RapidOCR (PyPI only, no weights)
make bench-capture                   # VM on Xorg, 1920x1080: screenshots + ground truth for bench/scenarios.txt
make bench ENGINE=truth              # harness self-check: 100% recall
make bench ENGINE=rapidocr THREADS="4 8" RUNS=3
make bench-report                    # markdown table + the verdict from the D0 thresholds
```

`KILAT_BENCH_DETECT=1 make bench ENGINE=kilat TAG=detect` runs the Rust icon detector (needs `icon_detect_v3_800.onnx` in `~/.local/share/kilat/models`).

Engines (`bench/engines/NAME.py`, a class with `run(png) -> {"boxes", "texts"}`): `null` (floor), `truth` (ceiling),
`rapidocr`, `kilat` (the Rust OCR: build `cargo build --release -p kilat` first), `yolo_onnx` (any YOLO-style ONNX detector: `KILAT_BENCH_MODEL`, `KILAT_BENCH_SIZE`), `llamacpp`
(timing only: `KILAT_LLAMA_BIN`, `KILAT_BENCH_MODEL`, `KILAT_BENCH_MMPROJ`). Add one by dropping a file in that folder.
`bench/fetch.sh URL` downloads a weight file and prints its sha256; read the model's licence first and record both.

How it measures: a run is pinned to the first N cores (`--threads`), one warm-up call, then R timed calls per screenshot;
the table gives the median across screenshots. Box recall is the share of interactive elements matched at IoU 0.5;
label text recall is the share of non-interactive labels (text drawn on screen) found by exact or 0.8-similar match; "interactive names OCR misses" is the share of named buttons and links whose name is not on screen as text (icon-only controls such as Back or Close), the part a detector plus icon naming must cover. Ground truth comes from AT-SPI on an Xorg
guest: GTK4 apps report screen origin 0,0 even there, so `truth.py` adds the window origin read from the X server
(or trusts real screen coordinates where a toolkit gives them). Window extents run about 4 px off for GTK4.

Limits: four apps and a handful of states, so numbers are indicative; this host is faster than a typical laptop, so
compare at 4 threads and say so; Settings never appears in AT-SPI so it has no truth and is skipped.
