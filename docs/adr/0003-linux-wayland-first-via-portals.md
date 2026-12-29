# ADR-0003: Build Linux first on GNOME Wayland through XDG portals, then X11, Windows, macOS

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

The target dev machine is Ubuntu 24.04 running a GNOME Wayland session. The earlier recommendation to start on X11 did
not fit it. Wayland forbids unprivileged global screen capture and synthetic input, except through the XDG desktop
portals: ScreenCast (frames over PipeWire) and RemoteDesktop (pointer and keyboard events), both of which ask for
user consent and can return a restore token. GNOME 46 offers no always-on-top or global-shortcut portal for
clients, no layer-shell, and no active-window query.

## Decision

The first backend is GNOME Wayland using the ScreenCast and RemoteDesktop portals with persisted restore tokens.
No root, no `uinput`, no `input` group membership. The X11 session is a later, cheap backend and the documented
fallback. Windows and macOS follow. Slice V1 exists to prove consent persists before anything else is built.

## Alternatives considered

| Option | Why not |
|--------|---------|
| X11 first | The dev machine does not run X11 by default, and Ubuntu is moving away from it |
| `uinput` or libinput access | Needs elevated privileges and fails the "no sudo, install as a user" goal |
| Compositor-specific extensions | Locks to one desktop and breaks on GNOME upgrades |

## Consequences

The riskiest unknown is tackled first. Features that need compositor cooperation are out of the MVP: overlays,
mouse-takeover detection, global stop hotkey from inside the app, per-app rules. Stop works through a
desktop-bound shortcut (ADR-0006). KDE and wlroots compositors are untested until someone tries them. If consent
cannot persist on GNOME 46, the plan falls back to the Xorg session and the pitch for Wayland changes.

## Measured on GNOME 46 (headless test session, 2026-12-28)

- Consent persists: the second `kilat probe` with the saved restore token showed no dialog.
- A click after a single instant pointer jump is ignored by GTK. Approaching in small steps with short pauses works.
- GNOME drops the first input event of every fresh RemoteDesktop session, whether it comes through the portal or
  through Mutter's own D-Bus API, and with or without a click before it. Shift, Pause and F24 taps did not absorb it.
  A VoidSymbol key tap does, so the backend sends one before the first typed text. With that, five fresh sessions
  each typed a 40-character string with no loss (`testenv/typing_check.sh`).
- The portal dialog's "Allow Remote Interaction" toggle is off by default. Without it the session has no input
  devices, and the backend now returns an error saying so instead of failing on the first click.

## Refinement (V5 build)

The X11 backend (`backends/x11.rs`) uses `x11rb` (MIT or Apache-2.0, pure Rust, no libxcb): capture is GetImage on the root
window, input is the XTEST extension. There is no consent dialog and no warm-up key. A keysym the layout lacks is bound to
the last keycode for the moment it is typed (both columns, or the server folds it to lower case) and restored after.
`backends::Screen` is the enum the CLI holds, since `Computer` is not object safe. Checked on a private Xvfb: a click and
unicode text typed into a GTK text view, and a self-contained test that watches the events another X client receives.
