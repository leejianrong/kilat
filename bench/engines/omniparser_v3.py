# Apache-2.0
"""OmniParser icon_detect_v3 (MIT, YOLOv9-E) exported to ONNX by bench/export_omniparser.py, on onnxruntime CPU.
Decodes the three stride heads as the model card describes. KILAT_BENCH_MODEL=icon_detect_v3_1280.onnx,
KILAT_BENCH_SIZE=1280 (must match the export), KILAT_BENCH_CONF=0.05, KILAT_BENCH_LOWMEM=1."""
import os

STRIDES = (8, 16, 32)


def nms(boxes, scores, thr):
    """Greedy NMS on [x1, y1, x2, y2] numpy rows; returns kept indices, best score first."""
    import numpy as np
    order, keep = np.argsort(-scores), []
    while order.size:
        i = order[0]
        keep.append(i)
        rest = order[1:]
        iw = np.minimum(boxes[i, 2], boxes[rest, 2]) - np.maximum(boxes[i, 0], boxes[rest, 0])
        ih = np.minimum(boxes[i, 3], boxes[rest, 3]) - np.maximum(boxes[i, 1], boxes[rest, 1])
        inter = np.clip(iw, 0, None) * np.clip(ih, 0, None)
        area = lambda b: (b[..., 2] - b[..., 0]) * (b[..., 3] - b[..., 1])
        order = rest[inter / (area(boxes[i]) + area(boxes[rest]) - inter) <= thr]
    return keep


def decode(outputs, scale, size, conf=0.05, iou=0.45, max_candidates=3000):
    """outputs: [cls0, ltrb0, cls1, ltrb1, cls2, ltrb2] -> [[x, y, w, h]] in original pixels, plus scores."""
    import numpy as np
    boxes, scores = [], []
    for i, stride in enumerate(STRIDES):
        cls = 1 / (1 + np.exp(-outputs[2 * i][0, 0]))
        l, t, r, b = outputs[2 * i + 1][0]
        g = cls.shape[-1]
        gy, gx = np.meshgrid(np.arange(g, dtype=np.float32), np.arange(g, dtype=np.float32), indexing="ij")
        cx, cy = gx + 0.5, gy + 0.5
        boxes.append(np.stack([(cx - l) * stride, (cy - t) * stride, (cx + r) * stride, (cy + b) * stride], -1).reshape(-1, 4))
        scores.append(cls.reshape(-1))
    boxes, scores = np.concatenate(boxes), np.concatenate(scores)
    keep = scores > conf
    boxes, scores = boxes[keep], scores[keep]
    top = np.argsort(-scores)[:max_candidates]
    boxes, scores = boxes[top], scores[top]
    k = nms(boxes, scores, iou)
    boxes, scores = boxes[k] / scale, scores[k]
    return [[float(x1), float(y1), float(x2 - x1), float(y2 - y1)] for x1, y1, x2, y2 in boxes], scores.tolist()


class Engine:
    def __init__(self, threads):
        import onnxruntime as ort
        o = ort.SessionOptions()
        o.intra_op_num_threads, o.inter_op_num_threads = threads, 1
        if os.environ.get("KILAT_BENCH_LOWMEM"):  # no arena or memory-pattern planning: slower start, much smaller peak
            o.enable_cpu_mem_arena = o.enable_mem_pattern = False
        self.s = ort.InferenceSession(os.environ["KILAT_BENCH_MODEL"], o, providers=["CPUExecutionProvider"])
        self.size = int(os.environ.get("KILAT_BENCH_SIZE", "1280"))
        self.conf = float(os.environ.get("KILAT_BENCH_CONF", "0.05"))

    def run(self, png):
        import numpy as np
        from PIL import Image
        im = Image.open(png).convert("RGB")
        scale = min(self.size / im.width, self.size / im.height)
        canvas = Image.new("RGB", (self.size, self.size), (114, 114, 114))
        canvas.paste(im.resize((round(im.width * scale), round(im.height * scale)), Image.BILINEAR), (0, 0))  # top-left anchored
        x = np.asarray(canvas, dtype=np.float32).transpose(2, 0, 1)[None] / 255
        outs = self.s.run(None, {self.s.get_inputs()[0].name: x})
        boxes, _ = decode(outs, scale, self.size, self.conf)
        return {"boxes": boxes, "texts": []}
