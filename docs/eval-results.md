# App suite scores with real models

`kilat eval testenv/suite-apps.json --max-steps 15` on the Ubuntu 24.04 VM (X11 session, 1280x800), through OpenRouter,
one pass of four tasks per model. First scores (KIL-49), not a benchmark: one run each, so a task flipping on a rerun is
expected. Dated 2026-12-31.

| Model | Calculator | Files | Settings | Firefox | Total | Tokens in / out |
|---|---|---|---|---|---|---|
| `qwen/qwen4-35b-a3b` | pass, 10 steps | pass, 15 (hit the limit, check true) | fail, out of steps | pass, 10 | 3/4 | 191.8k / 5.1k |
| `qwen/qwen3-vl-30b-a3b-instruct` | fail, out of steps | fail, 12 steps | fail, 3 steps | fail, 14 steps | 0/4 | 183.8k / 3.4k |

Cost: about 3.5k input tokens per step (3 screenshots plus text) and about 100 output. The two runs billed $0.037 in
total on OpenRouter, a quarter of the pre-run estimate. A full pass of the suite is about 1.5 cents on qwen4 and 2.5 on
qwen3-vl-30b.

What the runs showed:
- `kilat eval` has no terminal, so a safety-gate prompt counts as a no. In the Firefox task qwen3-vl was asked to confirm
  pressing Enter on the address bar and the unanswered prompt denied it. Part of that 0/4 is the harness, not the model.
- Both models sometimes return a reply with no valid action ("invalid reply"); the loop retries and carries on.
- Not yet run: the local-model half of KIL-49, repeats (3 per task) and the other three allowed models.
