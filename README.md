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

**Status: early.** Works on Ubuntu 24.04 (GNOME on Wayland, or an X11 session) and, from a build, on Windows 11 (through
[cua-driver](https://github.com/trycua/cua), MIT). macOS is not started. It has been checked against a scripted fake
model in a container and VMs, not yet scored with a real one. Treat it as unfinished: prompt injection cannot be fully
prevented, and an action the model calls harmless is not checked. [`SLICES.md`](SLICES.md) has what comes next.

Safety: actions the model marks risky (delete, send, spend) wait for your yes, a second model call checks Enter presses
and low-risk edits, no answer counts as no, and `kilat stop` (or Ctrl-C) ends a run within a second.

## Try it without risk

```sh
git clone https://github.com/leejianrong/kilat && cd kilat
make testenv-typing     # headless GNOME in a container; expect `run 1 ok` to `run 5 ok` in about two minutes
make app-demo           # the desktop app on a private display; screenshots in dist/app-demo/
make app-window-check  # window modes, pin and remembered state, on a private display
make app-stop-check     # the global stop key (Ctrl+Alt+Esc) ends a run, on a private display
make app-seethrough-check  # the agent's screenshot omits the app window; its clicks pass through it
make app-steer-check    # a message typed mid-task reaches the model on its next step
make app-approve-check  # a held click shows a ringed crop; Enter allows, Esc denies
make app-meter-check    # spend in the app, a cost cap that stops the task, a model picker
make app-video          # the same as a 40-second captioned mp4, dist/app-demo/kilat-demo.mp4
```

Both leave your desktop alone. `make help` lists the rest, including the VM suites. Build prerequisites are in
[`CONTRIBUTING.md`](CONTRIBUTING.md); there is no published release yet (`make package` builds a Linux tarball).

## Use it

On your own desktop, approve the portal dialog and turn on **Allow Remote Interaction** the first time. `kilat run`
moves the real pointer and types, so be at the screen:

```sh
make build
./target/debug/kilat settings set --model gpt-4o        # --base-url too; local Ollama: http://localhost:11434/v1 with --no-tools true
./target/debug/kilat settings set-key                   # hidden prompt; the key goes to the system keyring, never a file
./target/debug/kilat run "open the calculator and compute 17 times 23"
```

It prints each step, saves a JSONL trace and every screenshot it saw under `~/.local/state/kilat/sessions/<id>/`
(screenshots can show private content), and exits 0 when done, 1 on failure, 2 when stopped, 3 when it runs out of steps
or time. The first run asks you to accept a privacy notice (`kilat settings acknowledge` without a terminal).
`KILAT_API_KEY` in the daemon's environment wins over the keyring, which is how CI and Windows pass the key.

- `kilat probe --out frame.jpg [--act X Y "text"]` captures a frame, optionally clicks and types: a backend check.
- `kilat report` turns a session into one HTML page with every screenshot and action.
- `kilat eval suite.json` runs tasks with shell checks and prints a pass/fail table.
- `kilat run`, `eval` and `stop` talk to a background daemon (`docs/api.md`) that keeps a run going if you close the terminal.
- The desktop app (`app/`, Tauri) is a window and tray icon over the same API: task field, live steps with screenshots,
  Stop and a confirm dialog. Not packaged yet.

Windows needs `cua-driver` and the `kilat.exe` from CI's `kilat-windows` artifact; see [`docs/vm-testing.md`](docs/vm-testing.md).
Try anything that drives your input in the container or a VM first.

## Learn more

[`PLAN.md`](PLAN.md) covers scope and requirements, [`docs/adr/`](docs/adr) the decisions (Rust core, portals on
Wayland, any OpenAI-compatible model, safety enforced outside the model), and [`QUESTIONS.md`](QUESTIONS.md) the
decision register with a survey of related projects.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Licence

Apache-2.0. See [`LICENSE`](LICENSE).
