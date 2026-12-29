# ADR-0002: Rust daemon with one local API, Tauri UI and CLI as clients

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

The tool must run on Linux, Windows and macOS with low overhead, own capture and input at the OS level, and later run
without a local UI at all (hosted, ADR-0008). Two surfaces exist from the start: a command bar and a CLI. They must
not each carry their own agent logic.

## Decision

The core is a Rust headless daemon, started on demand in the user's desktop session. It exposes a versioned local
API (`/v1`) over a Unix socket, or a named pipe on Windows. It never listens on a network port. The CLI and the Tauri
shell (thin web UI) are both clients of that API. All state changes go through it, so there is one write path.

## Alternatives considered

| Option | Why not |
|--------|---------|
| Python with mss, pynput, PySide | Fastest prototype, but packaging, overlay quality and per-OS binaries get worse over time |
| Electron | Large runtime for a tool that sits idle in the background |
| Logic inside the UI process | Blocks headless use and a hosted backend, and duplicates logic in the CLI |

## Consequences

Rust has less ready-made computer-use code than Python, so more is written from scratch, and Wayland portal and
PipeWire work in Rust has rough edges. In return there is one agent implementation across every surface, a small
binary, and a clean path to run the same core remotely. Contributors need Rust.

## Refinement (V4 build)

The API is HTTP/1.1 with JSON and server-sent events over the Unix socket, so a web UI and `curl` can both use it
(`docs/api.md`). The daemon runs one session at a time and rejects a second start with the active id. The API key stays
out of the protocol: it comes from the daemon's environment until the keyring lands. The daemon is a subcommand of the
`kilat` binary for now (`kilat daemon`), which keeps one artifact to ship.

## Refinement (V4 settings)

Settings (endpoint, model, tool-call mode, privacy acknowledgement) live in `~/.config/kilat/settings.json`, mode 0600,
with nothing secret in it. The API key lives only in the Secret Service keyring and is write-only over the API. The
daemon looks it up when a session starts and hands it to the provider, whose `Debug` output redacts it. A start is
refused (412) until the privacy notice is accepted, so a UI cannot skip it. Other OSes get their keyring backends with
their slices. `secret-service` 6 is used rather than the `keyring` crate because `keyring` 3 pulls `zbus` 4, which
`cargo deny` rejects for RUSTSEC-2026-0724.
