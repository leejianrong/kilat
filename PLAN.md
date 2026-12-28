# Freefall: Plan

Status: agreed (round 1) · Milestone: MVP · Working name `freefall`, rename freely.

## Problem

OpenAI's Skydive lets you say what you want and watches your screen while a model clicks and types for you. It is
closed, paid, tied to ChatGPT's own model, and ships for macOS first. People on Linux, people who want to use
Claude, Gemini or a local model, and people who will not stream their screen to one vendor have nothing equivalent
that is local, model-agnostic and works across operating systems.

Open computer-use agents exist, but most are tied to one model family or one OS, and Linux on Wayland (the default
on Ubuntu today) is badly served because it forbids the unrestricted screen grabs and fake input that older tools relied on.

## Solution

You type a task into a small command bar (or run `freefall run "..."`). Freefall looks at your screen, asks the
vision model you configured what to do next, and moves the real pointer and types for you, one step at a time, until
the task is done or you stop it. You pick the model: any OpenAI-compatible endpoint, hosted or local. A visible
indicator shows when it is in control, anything destructive pauses for your confirmation, and one keystroke or
click stops it. Nothing leaves your machine except the screenshots sent to the model you chose.

Later milestones add a perception layer so models with no vision can still operate a UI, then a hosted option for
mainstream users.

## Users and actors

- **Primary (MVP):** developers and power users on Ubuntu, Windows and macOS who bring their own API key or run
  a local model. (Q1)
- **Later:** mainstream users on a hosted service. (Q2, deferred)
- **Actors:** the human, the agent loop, the model (untrusted: its output is checked before execution), and web
  or app content on screen (untrusted: it can carry prompt injection). When the human and the agent conflict, the
  human wins: stop always works and the agent cannot disable it.

## Scope

**In the MVP**
- Task in, finished UI work out, on Ubuntu 24.04 GNOME Wayland first, then X11, Windows and macOS.
- Any OpenAI-compatible chat endpoint with image input, including Ollama.
- Typed tasks via CLI and a Tauri command bar. Step-by-step trace log.
- Executor-enforced safety: confirm destructive actions, step and time budgets, stop control.
- Local-only operation, no telemetry, API keys in the OS keyring.

**Out of the MVP**
- Voice input. Typing first, push-to-talk with local speech-to-text is the first follow-up. (Q6)
- On-screen overlays and annotations like Skydive's. GNOME Wayland gives clients no always-on-top or global input
  view, so this needs a separate design. (Q24)
- Per-app allowlists. Wayland gives clients no active-window information. (Q26)
- Detecting the user grabbing the mouse. Stop is explicit instead. (Q25)
- The perception layer for text-only models, and the hosted service. Both are planned, not built; the MVP only
  leaves the seams (ADR-0004, ADR-0008).
- Streaming video or audio-token input. No general vision model takes it. (ADR-0004)

**Roadmap after the MVP (not scheduled)**
1. **Perception layer.** Turn the screen into text for models with no vision: accessibility tree plus OCR plus a
   UI-element detector, with element IDs the model can act on. The same layer powers the optional "marks" mode for
   weak vision models. (Q5, Q10)
2. **Hosted option.** Run the agent against a cloud desktop or a relay to the user's machine, with accounts and
   billing. (Q2, Q27)

## Requirements

| ID | Requirement | Status |
|----|-------------|--------|
| R0 | A user can give a plain-language task and have it carried out on their own desktop by a model they choose | Core goal |
| R1 | Works on Ubuntu GNOME Wayland, then X11, Windows 11 and macOS 26 | Must-have |
| R2 | Any OpenAI-compatible endpoint with image input works with no code change; switching model is a config edit | Must-have |
| R3 | The human can stop the agent within 1 second at any time, and destructive actions need confirmation | Must-have |
| R4 | A failed or abandoned run reports what was done and where it stopped, never silent partial work | Must-have |
| R5 | Runs fully locally with no telemetry; screenshots are not stored unless asked | Must-have |
| R6 | A repeatable task suite measures success per model and per OS | Must-have |
| R7 | The design does not block the perception layer or a hosted backend later | Must-have |
| R8 | Push-to-talk voice input | Nice-to-have |

Success targets are in the register (Q22): suite pass rate and per-step latency, not "works well".

## Shape

| Part | Mechanism | ADR |
|------|-----------|-----|
| S1 | A headless Rust daemon in the user session owns everything; CLI and Tauri UI are clients of one local API over a Unix socket | ADR-0002 |
| S2 | `Computer` interface with two calls: capture a frame, perform an input action. Backends: GNOME Wayland via XDG ScreenCast and RemoteDesktop portals, then X11, Windows, macOS | ADR-0003, ADR-0004 |
| S3 | Agent loop: observe, ask the model, validate the action, pass the safety gate, execute, repeat, ending at done, budget or stop | ADR-0004 |
| S4 | `Perceiver` interface turns a screen into an `Observation`. MVP implementation sends the raw screenshot. Element-ID observations come later behind the same interface | ADR-0004 |
| S5 | Provider client for OpenAI-compatible chat with tool calls, falling back to JSON-in-text for models without tool calling | ADR-0005 |
| S6 | Safety gate in the executor: action schema carries an intent field, a separate verifier call reviews risky actions, the human confirms destructive ones, budgets cap runs | ADR-0006 |
| S7 | Stop path that works on Wayland: a `freefall stop` command bound to a desktop-level shortcut, plus a stop button in the UI | ADR-0006 |
| S8 | Session store: one JSONL trace per session under the XDG data directory, frames kept only with `--keep-frames` | ADR-0008 |

## Affordances

**UI**

| Affordance | Place | Wires to |
|------------|-------|----------|
| Task field and Run button | Command bar | `POST /v1/sessions` |
| Live step list with the model's stated intent | Command bar, expandable | session event stream |
| Stop button, always visible during a run | Command bar and tray icon | `POST /v1/sessions/{id}/stop` |
| Confirm / Deny dialog for destructive actions | Command bar | `POST /v1/sessions/{id}/confirm` |
| Provider, model and key settings | Settings | config file and OS keyring |

**Non-UI**

| Affordance | Kind | Wires to |
|------------|------|----------|
| `freefall run "<task>"` | CLI, prints steps, exit code 0 done, 1 failed, 2 stopped, 3 budget | local API |
| `freefall stop` | CLI, for the desktop shortcut | local API |
| `freefall probe` | CLI, captures one frame and does a test click or type, for diagnosing backends | `Computer` |
| `freefall eval` | CLI, runs the task suite against a model | local API |
| Session JSONL trace | Store | S8 |
| Portal restore tokens | Store, in config dir | S2 |

## Implementation decisions

- **Action vocabulary:** click, double-click, right-click, drag, scroll, type text, key combo, wait, done, fail.
  Coordinates are in the pixel space of the frame the model saw; the executor rescales to the real screen. Each
  action carries a short `intent` string and the model's declared `risk` (none, sends, deletes, spends, other).
- **Observation:** one downscaled frame (default longest side 1568 px, configurable per model) plus the last N
  action results. History is trimmed by dropping old frames, never the task text.
- **Failure behaviour:** model timeout or HTTP error retries twice with backoff, then halts. An unparseable or
  invalid action is sent back for a fix up to twice, then halts. Every halt returns a report of steps taken and
  the last frame description. A run is never silently dropped. (Q17)
- **Concurrency:** one active session. A second start is rejected with an error naming the running session. (Q15)
- **Secrets:** keys live in the Secret Service keyring, never in config, traces or logs. Screenshots may contain
  secrets and go to the chosen provider, so first run shows a plain warning and local models are the documented
  private option. (Q18)
- **Versioning:** local API under `/v1`, trace and config files carry an integer `version`. (Q19)

## Testing approach

Test at the seams with the fewest layers: a fake `Computer` backed by a scripted screen and a fake provider
returning canned actions cover the loop and safety gate in milliseconds. The real backends are covered by
`freefall probe` and a small end-to-end task suite run on real desktops, since pixels, portals and input cannot be
mocked honestly. Model quality is measured by the suite with a fixed task list and pass criteria, never by
judging screenshots by eye. Per-slice plans are in `SLICES.md`.

## Assumed defaults

| ID | Assumed | Cost if wrong |
|----|---------|---------------|
| Q4 | Wayland-first via portals, even though F1 recommended X11 first | See Open risks: if consent cannot persist, V1 pivots to the X11 session |
| Q11 | OpenAI-compatible chat as the one provider interface | Add a second adapter for Anthropic or Gemini native APIs, about two days |
| Q22 | Targets: 7 of 10 suite tasks pass with the reference model, step overhead outside the model at most 500 ms | Retune thresholds, no rework |
| Q25 | No automatic mouse-takeover detection on Wayland | A bad run takes a deliberate stop instead of a mouse nudge |
| Q29 | X11 backend is a small add-on after the loop works | A day or two if Wayland proves too painful to demo |

## Open risks

- **Wayland consent and persistence (V1).** If GNOME 46 re-prompts for screen sharing on every run, the tool is
  unusable for a daily driver. V1 answers this first.
- **Click accuracy across models (V2).** Weak grounding may make "any model" mean "any model that clicks well".
  The suite exposes it, and the marks mode in the roadmap is the answer.
- **Stop reliability (V3).** A DE-level shortcut depends on GNOME keybinding setup the user can break. The
  in-UI button and budgets are the backstop.
- **Prompt injection.** Content on screen can instruct the model. The safety gate limits damage but cannot
  eliminate it, and the docs must say so.
- **Dependency licences (ADR-0001).** The UI-detector models planned for the perception layer need licence
  checks before adoption.
