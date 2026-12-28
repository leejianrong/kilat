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
