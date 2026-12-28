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

**Status: early.** Only the green box exists. On Ubuntu 24.04 (GNOME on Wayland), `kilat probe` captures the screen
through the desktop portals, clicks, and types, and consent persists between runs. The agent loop, model connection and
safety gate are next; see [`SLICES.md`](SLICES.md).

## Quick start

Needs Rust, `make`, `podman` and, on Ubuntu, `sudo apt install libpipewire-0.3-dev libclang-dev pkg-config`.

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

Coordinates are in pixels of the captured frame. Anything that lets a model drive your input should be tried in the
container or a VM first.

## Learn more

[`PLAN.md`](PLAN.md) covers scope and requirements. [`docs/adr/`](docs/adr) holds the decisions: Rust core, portals on
Wayland, any OpenAI-compatible model, safety enforced outside the model. [`QUESTIONS.md`](QUESTIONS.md) is the decision
register and includes a survey of related open-source projects.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Licence

Apache-2.0. See [`LICENSE`](LICENSE).
