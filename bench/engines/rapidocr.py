# Apache-2.0
"""RapidOCR (PP-OCR models on ONNX Runtime, Apache-2.0): text boxes and strings from the whole frame."""


class Engine:
    def __init__(self, threads):
        from rapidocr_onnxruntime import RapidOCR
        self.ocr = RapidOCR(intra_op_num_threads=threads, inter_op_num_threads=1)

    def run(self, png):
        found, _ = self.ocr(png)
        boxes, texts = [], []
        for quad, text, _conf in found or []:
            xs, ys = [p[0] for p in quad], [p[1] for p in quad]
            boxes.append([min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys)])
            texts.append(text)
        # Text boxes are not UI elements: report them as texts only, so detector recall is scored on the detector.
        return {"boxes": [], "texts": texts}
