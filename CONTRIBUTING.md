# Contributing

- Work from a card on the roadmap in [`SLICES.md`](SLICES.md). One branch per card, a PR into `main`, squash merge once CI is green.
- `make check` runs format, clippy and tests. `make hooks` installs it as a pre-push hook. `make deny` checks licences
  and advisories (`cargo install cargo-deny`).
- Keep diffs small, delete what your change replaces, and put the net `+N / -M` line count in the PR description.
- Every source file carries the Apache-2.0 header. Dependencies must be permissive or weak copyleft ([ADR-0001](docs/adr/0001-apache-2-licence.md)).
- Add a test for every fix. The loop is tested against a fake `Computer` and a fake provider. Real input paths are tested
  in the headless GNOME container (`make testenv-typing`, see [`testenv/README`](testenv/README)), never on your own desktop.
- On Linux you need PipeWire headers: `sudo apt install libpipewire-0.3-dev libclang-dev pkg-config`.
