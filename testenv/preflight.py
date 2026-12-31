#!/usr/bin/env python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Before a paid eval: is the key good, is each model allowed on it, and is enough credit left? (KIL-74)

    printf %s "$KEY" | preflight.py --repeat 3 MODEL [MODEL...]     key on stdin, never in argv or output

OpenRouter only: another base URL skips the account checks. Exit 0 when every check passes, 1 otherwise, each failure
saying what to fix. The cost estimate is the dearest pass seen for that model in docs/eval-runs, or $0.05 for a new one.
"""
import argparse, glob, json, os, re, sys, urllib.request

API = "https://openrouter.ai/api/v1"
NEW_MODEL_PASS = 0.05


def past_pass_cost(model, runs_dir):
    """Dearest single pass of this model in earlier runs, or None."""
    best = None
    for d in glob.glob(os.path.join(runs_dir, "*" + model.replace("/", "_"))):
        try:
            usage = [float(x) for x in re.findall(r"usage ([\d.]+)", open(os.path.join(d, "usage.txt")).read())]
            passes = len(re.findall(r"^passed ", open(os.path.join(d, "eval.log")).read(), re.M))
        except OSError:
            continue
        if len(usage) >= 2 and passes:
            per = (usage[-1] - usage[0]) / passes
            best = per if best is None else max(best, per)
    return best


def problems(models, allowed, remaining, repeat, runs_dir):
    """Every reason not to start, as sentences. `allowed` is the key's model ids; empty means the guardrail blocks all."""
    out = []
    if not allowed:
        out.append("the key can use no models: check the OpenRouter guardrail and the key's model allow list")
    need = 0.0
    for m in models:
        if allowed and m not in allowed:
            out.append(f"{m} is not allowed for this key: add it in the OpenRouter dashboard")
        need += (past_pass_cost(m, runs_dir) or NEW_MODEL_PASS) * repeat
    if remaining is not None and remaining < need:
        out.append(f"estimated spend ${need:.2f} is more than the ${remaining:.2f} left on the key today")
    return out


def get(path, key):
    req = urllib.request.Request(API + path, headers={"Authorization": "Bearer " + key})
    with urllib.request.urlopen(req, timeout=20) as r:
        return json.load(r)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--runs", default=os.path.join(os.path.dirname(__file__), "..", "docs", "eval-runs"))
    ap.add_argument("models", nargs="+")
    a = ap.parse_args()
    key = sys.stdin.readline().strip()
    if not key:
        sys.exit("preflight: no key on stdin")
    try:
        remaining = get("/key", key)["data"]["limit_remaining"]
        allowed = {m["id"] for m in get("/models/user", key)["data"]}
    except Exception as e:  # network, 401 and so on; never print the request, it holds the key
        sys.exit(f"preflight: OpenRouter did not accept the key or could not be reached ({type(e).__name__}): {e}")
    found = problems([m.split(":")[0] for m in a.models], allowed, remaining, a.repeat, a.runs)
    for f in found:
        print("preflight:", f, file=sys.stderr)
    if not found:
        print(f"preflight ok: {len(a.models)} model(s) allowed, ${remaining:.2f} left")
    sys.exit(1 if found else 0)


if __name__ == "__main__":
    main()
