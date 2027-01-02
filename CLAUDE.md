# Kilat

Open-source, cross-platform computer-use agent: a vision model of the user's choice drives the screen, mouse and
keyboard. Rust workspace (`crates/core`, `crates/cli`). Design lives in `PLAN.md`, `SLICES.md`, `QUESTIONS.md` and
`docs/adr/`; read the relevant ADR before changing a design. Where docs and code disagree, trust the code and fix the docs.

## Rules that matter most
- **Never run anything that moves the pointer or types (`kilat probe --act`, the agent loop) on the user's real desktop**
  unless they ask and are at the screen. Test in the headless GNOME container: `make testenv-typing`.
- No `Co-Authored-By` trailer in commits and no "Generated with" line in PR text.
- Apache-2.0 header on every source file. No GPL/AGPL dependencies (ADR-0001); `make deny` checks.

## How
- `make check` is the gate (fmt, clippy, tests). `make hooks` installs it as the pre-push hook. CI runs the same plus `deny`.
- Linux builds need PipeWire headers. This box has no sudo, so they sit in `~/.local/pw-dev` and the Makefile points
  `PKG_CONFIG_PATH` and bindgen at them. Use `make`, not bare `cargo build`.
- Write code with the `lean-code` skill (smallest diff, delete what you supersede, comment only a non-obvious why,
  put the net `+N / -M` in the PR). Gates and tests follow `dev-playbook`: a test for every fix.
- One branch per card off `main`, PR only, squash merge once CI is green (`scripts/land PR [CARD]` waits for CI, merges,
  updates main and moves the card). Work the Pandan board KIL and move cards as you go.
- Loop tests use a fake `Computer` and a fake provider. Real backends are checked by `kilat probe` and the container suite.
- **First cut before paid runs:** `make vm-haiku TASKS="h7 x4"` runs kilat in the VM with a Haiku subagent as the model
  (semula; `docs/vm-testing.md`). Use it to catch bugs, bad checks and rough spots before any OpenRouter scoring.
- **Checkpoints:** after an epic or batch lands and is measured, tag it `v0.1.0-alpha.N` and add a row to `docs/checkpoints.md`
  (pushing a tag only makes a draft release). Runs carry the version in the trace header and `results.json`.
- Perception (OCR, detector, small VLM) latency and recall: `bench/README.md` (`make bench-*`).
- Tests that need real apps or a real login session run in a KVM VM (Ubuntu `make vm-up`, Windows 11 `make win-up`, then
  `make vm-eval` / `make win-eval`): read `docs/vm-testing.md` first. `VNC=1` on either `up` lets a human watch on localhost.
  **Stop the VM (`make vm-down` / `make win-down`) as soon as a run ends and never leave one running idle**: each takes 6 GB
  of RAM on a shared box (an OOM kill hit another agent).
- `make app-demo` runs the Tauri app on a private Xvfb with a fake model; never open the app and press Start on the real desktop.
  `make check` skips `app/`: run `cd app && cargo fmt && cargo clippy -- -D warnings` before an app PR, and `make app-window-check app-stop-check`.
  The page is embedded at build time, so `cargo build` again after editing `app/ui`.
- `testenv/README` explains the container and its helper scripts (they use Mutter's own D-Bus API, only to approve the
  portal dialog and take screenshots).
