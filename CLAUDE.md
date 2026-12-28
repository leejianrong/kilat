# Kilat

Open, cross-platform computer-use agent (Skydive alternative). Read `PLAN.md`, `SLICES.md`, `docs/adr/` before changing design.
Trust the code over the docs where they differ.

## Commands
- `make check` — fmt, clippy, tests. Run before every push (`make hooks` installs it as pre-push).
- Linux builds need PipeWire headers. No sudo here, so they live in `~/.local/pw-dev`; the Makefile sets `PKG_CONFIG_PATH`.
- Dev box is Ubuntu 24.04 GNOME Wayland. Real-desktop checks run through `kilat probe`.

## Conventions
- Writing code: follow the `lean-code` skill. Read what exists first, write the smallest diff, delete what the change supersedes,
  comment only a non-obvious why, and put the net line change (`+N / -M`) in the PR description.
- Setup and gates follow the `dev-playbook` skill: `make check` locally, the same checks in CI, a test for every fix.
- One branch per slice or card off `main`, PR-only, squash merge once `make check` is green.
- Apache-2.0 header on every source file. No GPL/AGPL dependencies (ADR-0001).
- Tests: fake `Computer` and fake provider for the loop; real backends are checked by `probe` and the eval suite.
- Board: Pandan board FRF. Work cards, move them as you go.

## Test environment (`testenv/`)
- Headless GNOME session in podman, so the agent never drives the real desktop: `podman build -t kilat-testenv testenv`,
  then run it with `target/debug/kilat` and `testenv/` mounted (see `testenv/README`). `press.py`, `click.py` and `shot.py`
  drive and photograph the session through Mutter's own D-Bus APIs, and are used only to approve the portal dialog and to look.
