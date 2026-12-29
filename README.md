# Kilat

[![CI](https://github.com/leejianrong/kilat/actions/workflows/ci.yml/badge.svg)](https://github.com/leejianrong/kilat/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Tell your computer what you want and a vision model of your choice looks at the screen and does it with the real mouse and
keyboard. An open, cross-platform take on OpenAI's Skydive: any OS, any model with vision, runs locally. *Kilat* is Malay
for lightning.

```mermaid
flowchart LR
  T[Task] --> L[Agent loop]
  L -->|screenshot| M[Your model<br/>any OpenAI-compatible API]
  M -->|click / type action| G[Safety gate]
  G -->|confirmed| C[Computer backend<br/>Wayland, X11, Windows, macOS]
  C --> L
  classDef done fill:#d9f0ee,stroke:#0a7f78
  class C done
```

**Status: early.** On Ubuntu 24.04 (GNOME on Wayland, or an X11 session), `kilat run` lets a vision model drive the screen through the
desktop portals, and consent persists between runs. It has been checked against a scripted fake model in a container, not yet
against a real one. Actions the model marks risky (delete, send, spend) wait for your yes on the terminal, a second model call checks Enter presses and low-risk edits, and no answer counts as no. `kilat stop` (or Ctrl-C) ends a run within a second with exit code 2, and no more than 2 actions start per second. Treat it as unfinished: prompt injection cannot be fully prevented, and an action the model calls harmless is not checked. See
[`SLICES.md`](SLICES.md) for what comes next.

## Install (Ubuntu 24.04, x86-64)

No release is published yet. Build the tarball yourself (needs the build tools below), then install it for your user, no sudo:

```sh
make package                                    # dist/kilat-VERSION-linux-x86_64.tar.gz and a .sha256
tar xzf dist/kilat-*.tar.gz && ./kilat-*/install.sh      # ~/.local/bin/kilat; tells you if libpipewire-0.3-0t64 is missing
```

Pushing a `v*` tag makes CI build the same tarball and open a draft release for a person to publish.

## Quick start

Needs Rust, `make`, `podman` and, on Ubuntu, `sudo apt install libpipewire-0.3-dev libclang-dev pkg-config`. An X11-only build needs none of that: `cargo build --no-default-features` drops the Wayland backend and its PipeWire dependency.

```sh
git clone https://github.com/leejianrong/kilat && cd kilat
make testenv-typing
```

This builds Kilat and runs it inside a headless GNOME session in a container: it approves the screen-share dialog,
captures a frame, then clicks and types 40 characters five times and checks every character arrived. Expect about two
minutes, and `run 1 ok` to `run 5 ok`.

## Usage

On your own desktop (GNOME on Wayland), approve the portal dialog and turn on **Allow Remote Interaction** the first time:

```sh
make build
./target/debug/kilat probe --out frame.jpg                          # capture one frame
./target/debug/kilat probe --out frame.jpg --act 640 400 "hello"    # click at 640,400 and type; moves your real pointer
```

To give a task to a model (hosted, or local through Ollama's OpenAI-compatible endpoint). This moves the real pointer and types:

```sh
./target/debug/kilat settings set --model gpt-4o       # saved; --base-url and --no-tools true likewise (local Ollama: http://localhost:11434/v1)
./target/debug/kilat settings set-key                   # hidden prompt; the key goes into the system keyring, never a file
./target/debug/kilat run "open the calculator and compute 17 times 23"
./target/debug/kilat run --base-url http://localhost:11434/v1 --model qwen2.5vl --no-tools "..."   # flags override the saved settings
```

The first `kilat run` shows a privacy notice (screenshots of your screen go to the model you chose and are kept on this computer) and asks you to accept it once; without a terminal, run `kilat settings acknowledge`. Settings are in `~/.config/kilat/settings.json` (no secrets); the key is in the Secret Service keyring (GNOME Keyring, KWallet), and `kilat settings` shows everything except the key. `KILAT_API_KEY`, if set in the daemon's environment, wins over the keyring; use it for CI. A local model needs no key.

It prints each step, saves a JSONL trace and every screenshot it saw under `~/.local/state/kilat/sessions/<id>/` (screenshots can show private content), and exits 0 when done, 1 on failure, 2 when stopped, 3
when it runs out of steps (`--max-steps`, default 30) or time (`--max-time`, default 300 s). `--no-tools` is for models
without tool calling. Run `kilat install-shortcut` once to bind Ctrl+Alt+K to `kilat stop` in GNOME; that changes your desktop settings, and I have not yet checked a real key press fires it. `make testenv-run` runs the same command in the container against a scripted fake model.

`kilat run`, `kilat eval` and `kilat stop` are clients of a background daemon (`kilat daemon`, `docs/api.md`): the first run starts it if none is running (its log is `~/.local/state/kilat/daemon.log`), it serves one session at a time over a Unix socket, and a run keeps going if you close its terminal, so `kilat stop` still reaches it. `make testenv-daemon` exercises the API in the container.

The desktop app (`app/`, Tauri; build notes in CONTRIBUTING) is a window and tray icon over the same API: a task field, the live steps with screenshots, an always-visible Stop and a confirm dialog. It starts the daemon if none is running. It is not packaged yet, and it needs a model set first (`kilat settings set`).

`kilat report` turns the newest session (or one you name) into a single HTML page with every screenshot, intent and action, written next to the trace and printed; it contains the screenshots, so treat it like them.

`kilat eval suite.json` runs a list of tasks, each with a shell check, and prints a pass/fail table; `make testenv-eval` runs the
container suite in `testenv/suite.json`.

For `probe`, coordinates are in pixels of the captured frame. Anything that lets a model drive your input should be tried in the
container or a VM first.

## Learn more

[`PLAN.md`](PLAN.md) covers scope and requirements. [`docs/adr/`](docs/adr) holds the decisions: Rust core, portals on
Wayland, any OpenAI-compatible model, safety enforced outside the model. [`QUESTIONS.md`](QUESTIONS.md) is the decision
register and includes a survey of related open-source projects.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Licence

Apache-2.0. See [`LICENSE`](LICENSE).
