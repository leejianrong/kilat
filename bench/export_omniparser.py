# Apache-2.0
"""One-off: export OmniParser icon_detect_v3 (MIT TorchScript) to ONNX so the benchmark runs it on onnxruntime, the runtime
we would ship. Run with the torch env: ~/.local/share/kilat-bench/venv-torch/bin/python bench/export_omniparser.py [SIZE]."""
import os
import sys

import torch

D = os.environ.get("KILAT_BENCH_DIR", os.path.expanduser("~/.local/share/kilat-bench")) + "/models"
size = int(sys.argv[1]) if len(sys.argv) > 1 else 1280
model = torch.jit.load(f"{D}/icon_detect_v3.pt", map_location="cpu").eval()
x = torch.zeros(1, 3, size, size)
with torch.no_grad():
    outs = model(x)
print("outputs:", [tuple(o.shape) for o in outs])
dest = f"{D}/icon_detect_v3_{size}.onnx"
torch.onnx.export(model, x, dest, opset_version=17, dynamo=False, input_names=["images"],
                  output_names=[f"{k}{i}" for i in range(3) for k in ("cls", "ltrb")])
print("wrote", dest, os.path.getsize(dest) // 2**20, "MB")
