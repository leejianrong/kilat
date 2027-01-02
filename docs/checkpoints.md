# Checkpoints

A tag marks a version of Kilat we can run again and compare. Every trace header and every `results.json` carries the build's
`git describe` (`kilat --version` prints it), so a run says which checkpoint made it. Pushing a `v*` tag makes a draft release
(`.github/workflows/release.yml`); a person publishes it. Tags before `v0.1.0` keep `0.0.1` inside their tarball name.

Tag after each epic or batch lands and has been measured, then add a row here. Compare two checkpoints by running the same tasks
on both builds (`git checkout TAG && make build`, then `make vm-haiku` or `make vm-eval`) and reading the two results files.

| Tag | What it is | Haiku (VM, 40 steps) | Scored, hard suite (30 steps, 3 passes) |
|---|---|---|---|
| `v0.1.0-alpha.1` | Before harness batch 1: trace records, `ask` action, `--only`, debrief, key/VM fixes, no settle or diff | h1 pass 32 steps, x1 pass 33 to 37, h5 pass 3, h7 pass 3 (asked), x4 fail (asked at step 18) | deepseek-v4.1-flash 15/45 (33%), qwen4-35b-a3b 8/45 (18%) |
| `v0.1.0-alpha.2` | Harness batch 1: settle and diff line, repeat nudge, richer errors, plan note, `then` batches, `zoom`, generic tips, Inbox-at-start | Full hard suite, 15 tasks: 11 pass (73%). Fails: x2, x8 (csv lacks Notebook 3.20), h6 (asked, files left), x7 (asked, no mail). 242 decisions, 43 with `then`, 2 `zoom`. 376 Haiku calls, about $2.22 list price | not run |
