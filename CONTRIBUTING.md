# Contributing

- Work from a card on the roadmap in [`SLICES.md`](SLICES.md). One branch per card, a PR into `main`, squash merge once CI is green.
- `make check` runs format, clippy and tests. `make hooks` installs it as a pre-push hook. `make deny` checks licences
  and advisories (`cargo install cargo-deny`).
- Keep diffs small, delete what your change replaces, and put the net `+N / -M` line count in the PR description.
- Every source file carries the Apache-2.0 header. Dependencies must be permissive or weak copyleft ([ADR-0001](docs/adr/0001-apache-2-licence.md)).
- Add a test for every fix. The loop is tested against a fake `Computer` and a fake provider. Real input paths are tested
  in the headless GNOME container (`make testenv-typing`, see [`testenv/README`](testenv/README)), never on your own desktop.
- On Linux you need PipeWire headers: `sudo apt install libpipewire-0.3-dev libclang-dev pkg-config`.

## The desktop app (`app/`)

A Tauri 2 shell that only talks to the daemon's socket. It is its own Cargo project, outside the root workspace, so
`make check` and the core CI jobs do not need its system packages.

One time, on Ubuntu 24.04: `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev
libjavascriptcoregtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev`, and `cargo install
tauri-cli --version "^2" --locked`. Then `cd app && cargo build` (about 2 minutes cold) and `cargo run`.

`make app-demo` does all of that with a scripted fake model and an isolated config, and leaves screenshots of the idle, typed and running states in `dist/app-demo/` (`KEEP=1` keeps the display up).

Do not open it on a desktop you are working on to test it. Run it on a private Xvfb and look with `kilat probe`:
`Xvfb :98 -screen 0 1280x800x24 &`, then `DISPLAY=:98 GDK_BACKEND=x11 app/target/debug/kilat-app &` and
`DISPLAY=:98 XDG_SESSION_TYPE=x11 kilat probe --out /tmp/app.jpg`.

## Releases

`make package` builds `dist/kilat-VERSION-linux-ARCH.tar.gz` with its checksum (`scripts/package`, `scripts/install.sh`).
The `release` workflow does the same on a `v*` tag and creates a draft GitHub release; publishing it is a person's call.
Check a tarball in a clean `ubuntu:24.04` container (`install.sh` should say libpipewire is missing, then pass once
`libpipewire-0.3-0t64` is installed) and in the VM (`vm.sh ssh`, then `kilat probe`).
