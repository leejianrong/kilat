# Raw eval runs (KIL-49)

Every scored run of `testenv/vm_eval_live.sh` on the Ubuntu VM suite (`testenv/suite-apps.json`, 15 steps, one pass of four tasks, OpenRouter). Each folder holds the step-by-step `eval.log` and the OpenRouter credit before and after (`usage.txt`). Screenshots, traces and the desktop video stay in `dist/runs/` (git-ignored) because they are large. Summary and reading of the numbers: [../eval-results.md](../eval-results.md).

Tasks in the order calculator, files, settings, firefox; `P` pass, `f` fail. Cost is the key usage delta for the run in USD.

| Started (2026-12-31) | Model | Flags | Result | Passed | Tokens in / out | Cost | Note |
|---|---|---|---|---|---|---|---|
| 12:43 | `qwen/qwen4-35b-a3b` | none | `PffP` | 2/4 | 160.4k in / 6.4k out | $0.006 |  |
| 12:54 | `qwen/qwen3-vl-30b-a3b-instruct` | none | `ffff` | 0/4 | 194.0k in / 3.4k out | $0.028 |  |
| 13:05 | `qwen/qwen3-vl-30b-a3b-instruct` | --approve-low-risk --relative-coords | `fPfP` | 2/4 | 163.6k in / 2.8k out | $0.025 |  |
| 13:15 | `qwen/qwen3-vl-30b-a3b-instruct` | --approve-low-risk --relative-coords | `fPfP` | 2/4 | 148.3k in / 2.5k out | $0.023 |  |
| 13:19 | `qwen/qwen3-vl-30b-a3b-instruct` | --approve-low-risk --relative-coords | `PPfP` | 3/4 | 130.0k in / 2.2k out | $0.020 |  |
| 13:23 | `qwen/qwen3-vl-30b-a3b-instruct` | --approve-low-risk --relative-coords | `Pfff` | 1/4 | 198.0k in / 3.4k out | $0.031 |  |
| 13:29 | `qwen/qwen4-35b-a3b` | --approve-low-risk | `PfPP` | 3/4 | 134.6k in / 4.3k out | $0.004 |  |
| 13:32 | `qwen/qwen4-35b-a3b` | --approve-low-risk | `PPPP` | 4/4 | 123.4k in / 4.4k out | $0.004 |  |
| 13:35 | `qwen/qwen4-35b-a3b` | --approve-low-risk | `fPPP` | 3/4 | 123.8k in / 4.2k out | $0.004 |  |
| 13:41 | `deepseek/deepseek-v4.1-flash-1214` | --approve-low-risk | `PPPP` | 4/4 | 126.8k in / 8.3k out | $0.011 |  |
| 13:44 | `deepseek/deepseek-v4.1-flash-1214` | --approve-low-risk | `PPPP` | 4/4 | 92.9k in / 6.6k out | $0.008 |  |
| 13:46 | `deepseek/deepseek-v4.1-flash-1214` | --approve-low-risk | `PPPP` | 4/4 | 98.8k in / 6.4k out | $0.006 |  |
| 13:49 | `deepseek/deepseek-v4-flash-vision-exp` | --approve-low-risk | `ffff` | 0/4 | 32.2k in / 6.3k out | $0.011 | provider returned HTTP 429 (rate limited); not a model result |
| 13:52 | `deepseek/deepseek-v4-flash-vision-exp` | --approve-low-risk | `fffP` | 1/4 | 11.6k in / 2.4k out | $0.002 | provider returned HTTP 429 (rate limited); not a model result |
| 13:54 | `deepseek/deepseek-v4-flash-vision-exp` | --approve-low-risk | `ffff` | 0/4 | 1.2k in / 0.2k out | $0.001 | provider returned HTTP 429 (rate limited); not a model result |
| 13:55 | `qwen/qwen3-vl-235b-a22b-instruct` | --approve-low-risk --relative-coords | `ffff` | 0/4 | 30.5k in / 0.7k out | $0.005 | every reply put x and y in arrays (invalid); gave up at step 3 |
| 13:56 | `qwen/qwen3-vl-235b-a22b-instruct` | --approve-low-risk --relative-coords | `ffff` | 0/4 | 30.5k in / 0.7k out | $0.007 | every reply put x and y in arrays (invalid); gave up at step 3 |
| 13:57 | `qwen/qwen3-vl-235b-a22b-instruct` | --approve-low-risk --relative-coords | `ffff` | 0/4 | 30.5k in / 0.8k out | $0.007 | every reply put x and y in arrays (invalid); gave up at step 3 |

Flags `none` are the first two passes, before KIL-69 and KIL-70: gate prompts were auto-denied and qwen3-vl was read in pixels.
Folder names are `<date>-<time>-<model>`.
