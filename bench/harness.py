# Apache-2.0
"""Run one perception engine over the captured screenshots and record latency, memory and recall.
  harness.py run ENGINE [--threads N] [--runs R]     writes $DIR/results/ENGINE-tN.json and prints a summary
  harness.py report [FILES...]                       markdown table for the results (default: all) plus the D0 verdict
An engine is bench/engines/NAME.py with class Engine(threads) and run(png_path) -> {"boxes": [[x,y,w,h]]|None, "texts": [str]}.
Boxes of None mean "not scored" (e.g. a VLM timing run). $DIR is $KILAT_BENCH_DIR, default ~/.local/share/kilat-bench."""
import argparse
import glob
import importlib
import json
import os
import resource
import statistics
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
DIR = os.environ.get("KILAT_BENCH_DIR", os.path.expanduser("~/.local/share/kilat-bench"))
sys.path.insert(0, HERE)
import score  # noqa: E402

# Decision rules from the D0 plan (docs/research/perception-layer.md): pipeline latency at 4 threads, recalls.
FAST_S, SLOW_S, BOX_MIN, TEXT_MIN = 3.0, 10.0, 0.80, 0.90


def cases(data):
    for png in sorted(glob.glob(os.path.join(data, "*.png"))):
        truth = png[:-4] + ".truth.json"
        if os.path.exists(truth):
            yield os.path.basename(png)[:-4], png, json.load(open(truth))


def run(a):
    n = max(1, a.threads)
    os.sched_setaffinity(0, set(sorted(os.sched_getaffinity(0))[:n]))
    for v in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "ORT_NUM_THREADS"):
        os.environ[v] = str(n)
    t0 = time.perf_counter()
    engine = importlib.import_module("engines." + a.engine).Engine(n)
    load_s = time.perf_counter() - t0
    out = []
    for name, png, truth in cases(a.data):
        engine.run(png)  # warm-up: first call pays lazy initialisation
        ms, res = [], None
        for _ in range(a.runs):
            t = time.perf_counter()
            res = engine.run(png)
            ms.append((time.perf_counter() - t) * 1000)
        inter = [e["box"] for e in truth["elements"] if e["interactive"]]
        texts = [e["name"] for e in truth["elements"]]
        boxes = res.get("boxes")
        out.append({"case": name, "w": truth["w"], "h": truth["h"], "ms": [round(m, 1) for m in ms],
                    "box_recall": None if boxes is None else score.box_recall(inter, boxes),
                    "text_recall": score.text_recall(texts, res.get("texts", [])),
                    "n_pred": None if boxes is None else len(boxes)})
        print(f"  {name}: {statistics.median(ms):.0f} ms  boxes={out[-1]['box_recall']}  text={out[-1]['text_recall']}", file=sys.stderr)
    if not out:
        sys.exit(f"no cases in {a.data}: run `make bench-capture` first")
    meds = [statistics.median(c["ms"]) for c in out]
    res = {"engine": a.engine, "threads": n, "runs": a.runs, "load_s": round(load_s, 2), "cases": out,
           "median_ms": round(statistics.median(meds), 1), "max_ms": round(max(meds), 1),
           "box_recall": mean([c["box_recall"] for c in out]), "text_recall": mean([c["text_recall"] for c in out]),
           "peak_rss_mb": round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024), "cpus": len(os.sched_getaffinity(0))}
    os.makedirs(os.path.join(DIR, "results"), exist_ok=True)
    dest = os.path.join(DIR, "results", f"{a.engine}-t{n}.json")
    json.dump(res, open(dest, "w"), indent=1)
    print(f"{a.engine} t{n}: median {res['median_ms']} ms, boxes {fmt(res['box_recall'])}, text {fmt(res['text_recall'])}, "
          f"rss {res['peak_rss_mb']} MB -> {dest}")


def mean(xs):
    xs = [x for x in xs if x is not None]
    return round(sum(xs) / len(xs), 3) if xs else None


def fmt(x):
    return "-" if x is None else f"{x:.0%}"


def report(a):
    files = a.files or sorted(glob.glob(os.path.join(DIR, "results", "*.json")))
    rs = [json.load(open(f)) for f in files]
    print("| engine | threads | median ms | worst case ms | box recall | text recall | peak RSS MB | load s |\n|---|---|---|---|---|---|---|---|")
    for r in rs:
        print(f"| {r['engine']} | {r['threads']} | {r['median_ms']:.0f} | {r['max_ms']:.0f} | {fmt(r['box_recall'])} | "
              f"{fmt(r['text_recall'])} | {r['peak_rss_mb']} | {r['load_s']} |")
    print("\n" + verdict(rs))


def verdict(rs):
    at4 = {r["engine"]: r for r in rs if r["threads"] == 4}
    det, ocr = at4.get("yolo_onnx"), at4.get("rapidocr")
    if not (det and ocr):
        return "Verdict: needs yolo_onnx and rapidocr results at 4 threads."
    s = (det["median_ms"] + ocr["median_ms"]) / 1000
    lat = "local tier is the default" if s <= FAST_S else "local is a fallback" if s <= SLOW_S else "hosted-first"
    notes = []
    if det["box_recall"] is not None and det["box_recall"] < BOX_MIN:
        notes.append(f"detector recall {fmt(det['box_recall'])} < {BOX_MIN:.0%}: own detector moves up")
    if ocr["text_recall"] is not None and ocr["text_recall"] < TEXT_MIN:
        notes.append(f"OCR recall {fmt(ocr['text_recall'])} < {TEXT_MIN:.0%}: check engine and resolution")
    return f"Verdict: detector + OCR at 4 threads = {s:.1f} s per screenshot -> {lat}." + "".join(f"\n- {n}" for n in notes)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("engine")
    r.add_argument("--threads", type=int, default=4)
    r.add_argument("--runs", type=int, default=3)
    r.add_argument("--data", default=os.path.join(DIR, "data"))
    r.set_defaults(f=run)
    q = sub.add_parser("report")
    q.add_argument("files", nargs="*")
    q.set_defaults(f=report)
    a = p.parse_args()
    a.f(a)
