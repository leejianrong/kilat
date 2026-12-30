# Apache-2.0
"""A YOLO-style detector exported to ONNX (output [1, 4+classes, N], cx cy w h), run with onnxruntime on CPU.
KILAT_BENCH_MODEL=path.onnx  KILAT_BENCH_SIZE=1024 (square input, letterboxed)  KILAT_BENCH_CONF=0.25"""
import os


def nms(boxes, scores, thr=0.5):
    from score import iou
    keep = []
    for i in sorted(range(len(boxes)), key=lambda i: -scores[i]):
        if all(iou(boxes[i], boxes[j]) < thr for j in keep):
            keep.append(i)
    return keep


def decode(out, scale, pad, conf):
    """out: array [4+classes, N] -> list of [x, y, w, h] in the original image, after NMS."""
    import numpy as np
    out = np.asarray(out)
    scores = out[4:].max(axis=0)
    sel = scores >= conf
    cx, cy, w, h = out[0][sel], out[1][sel], out[2][sel], out[3][sel]
    boxes = [[float((x - bw / 2 - pad[0]) / scale), float((y - bh / 2 - pad[1]) / scale), float(bw / scale), float(bh / scale)]
             for x, y, bw, bh in zip(cx, cy, w, h)]
    sc = scores[sel].tolist()
    return [boxes[i] for i in nms(boxes, sc)]


class Engine:
    def __init__(self, threads):
        import onnxruntime as ort
        o = ort.SessionOptions()
        o.intra_op_num_threads, o.inter_op_num_threads = threads, 1
        self.s = ort.InferenceSession(os.environ["KILAT_BENCH_MODEL"], o, providers=["CPUExecutionProvider"])
        self.size = int(os.environ.get("KILAT_BENCH_SIZE", "1024"))
        self.conf = float(os.environ.get("KILAT_BENCH_CONF", "0.25"))

    def run(self, png):
        import numpy as np
        from PIL import Image
        im = Image.open(png).convert("RGB")
        scale = self.size / max(im.size)
        w, h = round(im.width * scale), round(im.height * scale)
        canvas = Image.new("RGB", (self.size, self.size), (114, 114, 114))
        pad = ((self.size - w) // 2, (self.size - h) // 2)
        canvas.paste(im.resize((w, h)), pad)
        x = np.asarray(canvas, dtype=np.float32).transpose(2, 0, 1)[None] / 255
        out = self.s.run(None, {self.s.get_inputs()[0].name: x})[0][0]
        return {"boxes": decode(out, scale, pad, self.conf), "texts": []}
