# Kilat

An open-source, cross-platform computer-use agent: tell it what you want, and a vision model of your choice looks at
your screen and drives the mouse and keyboard to do it. *Kilat* is Malay for lightning. It is an open alternative in the
spirit of OpenAI's Skydive, for any OS and any model with vision.

**Status: early.** Only the first slice exists. On Ubuntu 24.04 (GNOME on Wayland), `kilat probe` captures the screen
through the desktop portals, clicks, and types, and consent persists between runs. There is no agent loop or model
connection yet. See [`SLICES.md`](SLICES.md) for the roadmap.

## Try it

You need Rust, `make`, and PipeWire development headers. Then:

```sh
make check            # format, lint, tests
make build
./target/debug/kilat probe --out frame.jpg     # captures one frame; approve the portal dialog the first time
./target/debug/kilat probe --out frame.jpg --act 640 400 "hello"   # also clicks and types (moves your real pointer)
```

To test without touching your desktop, `make testenv-typing` runs everything inside a headless GNOME session in
a podman container (see [`testenv/README`](testenv/README)). Run anything that lets a model drive your input in that
container or a VM first.

## Design

[`PLAN.md`](PLAN.md) covers scope and requirements, [`docs/adr/`](docs/adr) holds the decisions (Rust core, portals on
Wayland, any OpenAI-compatible model, safety enforced outside the model), and [`QUESTIONS.md`](QUESTIONS.md) is the
decision register, including a survey of related open-source projects.

## Licence

Apache-2.0. See [`LICENSE`](LICENSE).
