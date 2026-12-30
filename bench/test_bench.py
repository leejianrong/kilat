# Apache-2.0
"""Unit tests for scoring, ground-truth building and the harness. Run: python3 bench/test_bench.py (stdlib; decode tests need numpy)."""
import json
import os
import struct
import sys
import tempfile
import unittest
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness  # noqa: E402
import score  # noqa: E402
import truth  # noqa: E402

try:
    import numpy
except ImportError:
    numpy = None


def tiny_png(path, w, h):
    raw = b"".join(b"\0" + b"\x20\x20\x20" * w for _ in range(h))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) +
                chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


class Score(unittest.TestCase):
    def test_iou(self):
        self.assertEqual(score.iou([0, 0, 10, 10], [0, 0, 10, 10]), 1.0)
        self.assertEqual(score.iou([0, 0, 10, 10], [20, 20, 5, 5]), 0.0)
        self.assertAlmostEqual(score.iou([0, 0, 10, 10], [5, 0, 10, 10]), 1 / 3)

    def test_box_recall(self):
        t = [[0, 0, 10, 10], [50, 50, 10, 10]]
        self.assertEqual(score.box_recall(t, [[1, 1, 10, 10]]), 0.5)
        self.assertEqual(score.box_recall(t, []), 0.0)
        self.assertIsNone(score.box_recall([], [[0, 0, 1, 1]]))

    def test_text_recall_tolerates_case_punctuation_and_a_typo(self):
        self.assertEqual(score.text_recall(["Save As…", "Cancel"], ["save as", "Cance1"]), 1.0)
        self.assertEqual(score.text_recall(["Save", "Quit"], ["Save"]), 0.5)
        self.assertIsNone(score.text_recall(["", "a"], ["x"]))


class Truth(unittest.TestCase):
    def test_keeps_shown_in_screen_interactive_and_texty_elements_only(self):
        w = lambda x, y, bw, bh: [x, y, bw, bh]
        lines = [{"role": "push button", "name": "OK", "showing": True, "window": w(10, 10, 50, 20)},
                 {"role": "label", "name": "Hi", "showing": True, "window": w(0, 0, 30, 10)},
                 {"role": "push button", "name": "hidden", "showing": False, "window": w(10, 10, 50, 20)},
                 {"role": "push button", "name": "off", "showing": True, "window": w(150, 10, 50, 20)},
                 {"role": "frame", "name": "win", "showing": True, "window": w(0, 0, 100, 100)},
                 {"role": "push button", "name": "none", "showing": True, "window": [None, 0, 5, 5]}]
        t = truth.build(lines, (200, 100), (5, 7))
        self.assertEqual([(e["name"], e["interactive"], e["box"]) for e in t["elements"]],
                         [("OK", True, [15, 17, 50, 20]), ("Hi", False, [5, 7, 30, 10])])

    def test_origin_matches_the_x_window_whose_size_less_its_shadow_equals_the_frame(self):
        lines = [{"role": "frame", "window": [0, 0, 360, 491]}]
        frames = [("0x1", 10, 10, 100, 100, 0, 0, 0, 0), ("0x2", 29, 19, 482, 613, 61, 61, 55, 67)]
        self.assertEqual(truth.origin(lines, frames), (90, 74))
        self.assertIsNone(truth.origin(lines, frames[:1]))

    def test_origin_trusts_a_toolkit_that_reports_real_screen_coordinates(self):
        lines = [{"role": "frame", "screen": [66, 69, 1854, 1011], "window": [0, 37, 1854, 1011]}]
        self.assertEqual(truth.origin(lines, []), (66, 32))


class Harness(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp()
        os.environ["KILAT_BENCH_DIR"] = self.d
        harness.DIR = self.d
        os.makedirs(self.d + "/data")
        tiny_png(self.d + "/data/a.png", 40, 30)
        with open(self.d + "/data/a.truth.json", "w") as f:
            json.dump({"w": 40, "h": 30, "elements": [{"role": "push button", "name": "OK", "box": [1, 1, 20, 10], "interactive": True},
                                                          {"role": "label", "name": "Hello", "box": [1, 15, 20, 10], "interactive": False}]}, f)

    def run_engine(self, name):
        class A:
            engine, threads, runs, data, tag = name, 1, 2, self.d + "/data", ""
        harness.run(A)
        return json.load(open(f"{self.d}/results/{name}-t1.json"))

    def test_the_truth_engine_scores_100_and_the_null_engine_scores_0(self):
        r = self.run_engine("truth")
        self.assertEqual((r["box_recall"], r["text_recall"]), (1.0, 1.0))
        r = self.run_engine("null")
        self.assertEqual((r["box_recall"], r["text_recall"]), (0.0, 0.0))

    def test_verdict_uses_the_latency_and_recall_rules(self):
        mk = lambda e, ms, b, t: {"engine": e, "threads": 4, "median_ms": ms, "box_recall": b, "text_recall": t}
        v = harness.verdict([mk("yolo_onnx", 500, 0.9, None), mk("rapidocr", 1500, None, 0.95)])
        self.assertIn("2.0 s", v), self.assertIn("default", v)
        v = harness.verdict([mk("yolo_onnx", 4000, 0.5, None), mk("rapidocr", 8000, None, 0.5)])
        self.assertIn("hosted-first", v), self.assertIn("own detector", v), self.assertIn("OCR label recall", v)
        v = harness.verdict([mk("omniparser_v3-1280", 3000, 0.9, None), mk("omniparser_v3-640", 600, 0.7, None),
                             mk("omniparser_v3-960", 1500, 0.85, None), mk("rapidocr", 900, None, 0.95)])
        self.assertIn("omniparser_v3-960", v)  # the fastest detector that meets the recall bar


@unittest.skipUnless(numpy, "numpy not installed (make bench-setup)")
class Decode(unittest.TestCase):
    def test_decode_scales_back_and_drops_duplicates_and_low_scores(self):
        from engines import yolo_onnx
        # rows: cx cy w h score; columns: candidates (a box, a near-duplicate, a far box, a low-scoring one)
        out = numpy.array([[60, 55, 100, 10], [60, 60, 100, 10], [40, 40, 20, 10], [20, 20, 20, 10], [0.9, 0.6, 0.8, 0.1]],
                          dtype=numpy.float32)
        boxes = yolo_onnx.decode(out, scale=0.5, pad=(10, 10), conf=0.25)
        self.assertEqual(boxes, [[60.0, 80.0, 80.0, 40.0], [160.0, 160.0, 40.0, 40.0]])


@unittest.skipUnless(numpy, "numpy not installed (make bench-setup)")
class OmniParserDecode(unittest.TestCase):
    def test_one_hot_cell_decodes_to_its_ltrb_box_scaled_back_and_duplicates_merge(self):
        from engines import omniparser_v3
        outs = []
        for g in (160, 80, 40):
            outs += [numpy.full((1, 1, g, g), -20, dtype=numpy.float32), numpy.full((1, 4, g, g), 2, dtype=numpy.float32)]
        outs[0][0, 0, 10, 20] = 5   # stride 8, cell (row 10, col 20): centre (20.5, 10.5) in cells, box +-2 cells
        outs[0][0, 0, 10, 21] = 4   # neighbour, overlaps heavily: merged away
        outs[4][0, 0, 3, 3] = 5     # stride 32, cell (3, 3)
        boxes, scores = omniparser_v3.decode(outs, scale=0.5, size=1280)
        self.assertEqual(len(boxes), 2)
        self.assertEqual(boxes[0], [(20.5 - 2) * 8 / 0.5, (10.5 - 2) * 8 / 0.5, 4 * 8 / 0.5, 4 * 8 / 0.5])
        self.assertGreater(scores[0], 0.99)


if __name__ == "__main__":
    unittest.main()
