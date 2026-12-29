# ADR-0006: Enforce safety in the executor, and stop through a desktop-bound command

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

The model's output is untrusted, and content on screen can carry prompt injection. Skydive pauses before sends and
deletes and lets the user retake control by moving the mouse. On GNOME Wayland the app cannot observe global input,
cannot stay on top, and cannot learn which app is focused, so some of those controls are unavailable.

## Decision

Safety lives in the executor, outside the model's control:

1. Every action must include `intent` and a declared `risk`. Missing fields are rejected.
2. Any action whose risk is not none goes to a separate verifier call (own prompt, the frame, the proposed action) that
   can escalate it.
3. Actions classed as destructive, sending, or spending need explicit human confirmation. No answer within the
   timeout counts as denial.
4. Hard caps on steps, wall time and actions per second. The model cannot raise them.
5. Stop is a daemon command, `kilat stop`. The installer binds it to a GNOME custom shortcut with `gsettings`. The UI
   also has an always-visible Stop button. Stop is never routed through the model.

## Refinement (V3 build)

Risk has five levels: none, low (easy to undo, such as typing), destructive, sending, spending. Destructive, sending and
spending go straight to a person. Low goes to the verifier, which can only escalate to a person. None runs freely
except Enter presses and text containing a newline, which also go to the verifier because they submit things. A
verifier that errors or gives an unclear answer counts as "confirm". A click the model calls risk none is never
checked, which is the main hole: the caps and the stop command bound the damage from it.

## Alternatives considered

| Option | Why not |
|--------|---------|
| Rely on the system prompt | Prompt injection defeats it |
| Global hotkey and mouse-move detection inside the app | Not possible for a Wayland client without privileged input access |
| Per-app allowlists | Wayland offers no active-window information |

## Consequences

Protection is real for anything the model or the verifier flags, and the damage from a missed case is bounded by
the caps. Misclassification is possible in both directions: too many prompts, or a missed destructive action. Stop
depends on the user's shortcut still being bound. The docs must say plainly that prompt injection cannot be fully
prevented.

## Refinement (V4 build)

The run lock and `kilat stop` by signal are gone. The daemon holds the one-active-session rule, and `kilat stop`,
Ctrl-C and the UI's Stop all end a session through the same API call, which the loop races against every wait without
asking the model. A confirmation is a pending answer on the session; no answer within the timeout, or end of input on
the terminal, is a no. Measured in the container: stop to exit 2 in under 10 ms.
