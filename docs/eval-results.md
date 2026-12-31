# App suite scores with real models

`kilat eval testenv/suite-apps.json --max-steps 15` on the Ubuntu 24.04 VM (X11 session, 1280x800), through OpenRouter,
one pass of four tasks per model. First scores (KIL-49), not a benchmark: one run each, so a task flipping on a rerun is
expected. Dated 2026-12-31.

| Model | Calculator | Files | Settings | Firefox | Total | Tokens in / out |
|---|---|---|---|---|---|---|
| `qwen/qwen4-35b-a3b` | pass, 10 steps | pass, 15 (hit the limit, check true) | fail, out of steps | pass, 10 | 3/4 | 191.8k / 5.1k |
| `qwen/qwen3-vl-30b-a3b-instruct` | fail, out of steps | fail, 12 steps | fail, 3 steps | fail, 14 steps | 0/4 | 183.8k / 3.4k |

Second pass the same day, run with `testenv/vm_eval_live.sh` (traces, screenshots and logs kept):

| Model | Calculator | Files | Settings | Firefox | Total | Tokens in / out |
|---|---|---|---|---|---|---|
| `qwen/qwen4-35b-a3b` | pass, 11 steps | fail, out of steps | fail, gave up after 9 | pass, 8 | 2/4 | 160.4k / 6.4k |
| `qwen/qwen3-vl-30b-a3b-instruct` | fail, out of steps | fail, out of steps | fail, 3 steps | fail, 14 steps | 0/4 | 194.0k / 3.4k |

qwen4 went 3/4 then 2/4 across the two passes (Files and Settings are borderline for it), so it needs the 3 repeats
before any ranking. Why qwen3-vl scores 0, from its traces:
- It sends coordinates in Qwen's relative 0-1000 space, not screenshot pixels: `point (23, 950) is outside the screenshot`
  on a 1280x800 frame, and in Files it clicked the same wrong spot nine times. Kilat needs a per-model coordinate scale.
- The safety gate held 10 harmless clicks (digits, Clear, Enter in the address bar) and the eval denied them all, which
  is the whole Calculator failure. See KIL-69.

After KIL-69 and KIL-70 (`--approve-low-risk`, `--relative-coords`), the same qwen3-vl model on the same suite:

| Model | Calculator | Files | Settings | Firefox | Total | Tokens in / out |
|---|---|---|---|---|---|---|
| `qwen/qwen3-vl-30b-a3b-instruct` | fail (typed 917x223, answered 391 anyway) | pass | fail (same click 14 times) | pass | 2/4 | 163.6k / 2.8k |

The 0/4 was mostly the harness. What is left is the model's own accuracy: wrong digits, a repeated click that does nothing.
Run it with `EVAL_FLAGS=--relative-coords testenv/vm_eval_live.sh qwen/qwen3-vl-30b-a3b-instruct`.

Three repeats per model (KIL-49), same setup as above, both with `--approve-low-risk` and qwen3-vl with `--relative-coords`.
Passes out of 3 per task:

| Model | Calculator | Files | Settings | Firefox | Pass rate | Run totals | Tokens in / out |
|---|---|---|---|---|---|---|---|
| `qwen/qwen4-35b-a3b` | 2/3 | 2/3 | 3/3 | 3/3 | 10/12 (83%) | 3/4, 4/4, 3/4 | 381.8k / 12.9k |
| `qwen/qwen3-vl-30b-a3b-instruct` | 2/3 | 2/3 | 0/3 | 2/3 | 6/12 (50%) | 2/4, 3/4, 1/4 | 476.3k / 8.1k |

All six passes cost about $0.09 on OpenRouter. Observations:
- qwen4's failures are not the same task each time (Files, then Calculator once each), so it is noisy rather than stuck.
  One Calculator failure was a confident `done` with the wrong result; the check caught it.
- qwen3-vl never passes Settings: it keeps clicking the same icon without the app opening. Its Files passes are
  sometimes a `failed` halt after the folder was already made, so the check, not the model's own report, scores them.
- Three runs per cell is still a small sample. Read a 2/3 as "sometimes", not as a rate.

All four allowed models, three passes each, same flags as above (qwen models: see the table before; the deepseek models in pixels):

| Model | Passes out of 12 | Per-run totals | Cost per pass | Verdict |
|---|---|---|---|---|
| `deepseek/deepseek-v4.1-flash-1214` | **12/12 (100%)** | 4/4, 4/4, 4/4 | $0.006 to $0.011 | Best so far. In Firefox it ran out of steps all three times, but the page was open, so the check passed. |
| `qwen/qwen4-35b-a3b` | 10/12 (83%) | 3/4, 4/4, 3/4 | $0.004 | Cheapest, a little noisy. |
| `qwen/qwen3-vl-30b-a3b-instruct` | 6/12 (50%) | 2/4, 3/4, 1/4 | $0.020 to $0.031 | Needs `--relative-coords`; weak on Settings. |
| `qwen/qwen3-vl-235b-a22b-instruct` | 0/12 | 0/4 x3 | $0.005 to $0.007 | Unusable as is: every click came back with `x` and `y` as arrays (`"x": [90, 559]`), which fails parsing, so it gave up at step 3. |
| `deepseek/deepseek-v4-flash-vision-exp` | not scored | | | The provider answered HTTP 429 (rate limited) on most calls, so 1 pass in 12 attempts says nothing about the model. |

Decision (Jian, 2026-12-31): drop both qwen3-vl models and the deepseek vision-exp model, and keep scoring only
`deepseek/deepseek-v4.1-flash-1214` and `qwen/qwen4-35b-a3b`. The qwen3-vl and vision-exp rows above stay as the record
of why; no further work on them. `--relative-coords` stays in Kilat for any future model that answers on a 0-1000 grid.

Raw logs for every run, with an index: [eval-runs/](eval-runs/README.md). On this suite the cheap models are close to the
ceiling, so it no longer separates them; harder tasks (KIL-59 to KIL-61) are what will.

Cost: about 3.5k input tokens per step (3 screenshots plus text) and about 100 output. The two runs billed $0.037 in
total on OpenRouter, a quarter of the pre-run estimate. A full pass of the suite is about 1.5 cents on qwen4 and 2.5 on
qwen3-vl-30b.

What the runs showed:
- `kilat eval` has no terminal, so a safety-gate prompt counts as a no. In the Firefox task qwen3-vl was asked to confirm
  pressing Enter on the address bar and the unanswered prompt denied it. `kilat eval --approve-low-risk` now answers yes
  to held actions the model itself rated none or low; destructive, sending and spending stay denied.
- Both models sometimes return a reply with no valid action ("invalid reply"); the loop retries and carries on.
- Not yet run: the local-model half of KIL-49.
