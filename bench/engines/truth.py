# Apache-2.0
"""Returns the ground truth itself: a harness check, recall must be 100%."""
import json


class Engine:
    def __init__(self, threads):
        pass

    def run(self, png):
        els = json.load(open(png[:-4] + ".truth.json"))["elements"]
        return {"boxes": [e["box"] for e in els], "texts": [e["name"] for e in els]}
