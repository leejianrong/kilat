# Apache-2.0
"""Scoring for the perception benchmarks: box recall (IoU) and text recall. Pure stdlib. Boxes are [x, y, w, h]."""
import difflib
import re


def iou(a, b):
    ax2, ay2, bx2, by2 = a[0] + a[2], a[1] + a[3], b[0] + b[2], b[1] + b[3]
    iw, ih = min(ax2, bx2) - max(a[0], b[0]), min(ay2, by2) - max(a[1], b[1])
    if iw <= 0 or ih <= 0:
        return 0.0
    inter = iw * ih
    return inter / (a[2] * a[3] + b[2] * b[3] - inter)


def box_recall(truth, pred, thr=0.5):
    """Share of truth boxes matched by some predicted box at IoU >= thr. None if there is nothing to find."""
    if not truth:
        return None
    return sum(any(iou(t, p) >= thr for p in pred) for t in truth) / len(truth)


def norm(s):
    return re.sub(r"[^a-z0-9]", "", s.lower())


def text_recall(truth, pred, thr=0.8):
    """Share of truth strings found in the predicted texts, exactly (after normalising) or by similarity >= thr."""
    truth = [norm(t) for t in truth if len(norm(t)) >= 2]
    if not truth:
        return None
    pred = [norm(p) for p in pred]
    joined = "".join(pred)
    hit = lambda t: t in joined or any(difflib.SequenceMatcher(None, t, p).ratio() >= thr for p in pred)
    return sum(hit(t) for t in truth) / len(truth)
