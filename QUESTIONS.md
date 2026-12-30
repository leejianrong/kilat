# Questions

Statuses: `DECIDED` (user answered) · `ASSUMED` (default taken, correct it if wrong) · `FORK` (waiting on the user) ·
`DEFERRED` (not needed this milestone).

## Open forks

None. Round 1 closed on 2026-12-27.

## Register

| ID | Question | Status | Answer or default | Landed |
|----|----------|--------|-------------------|--------|
| Q1 | Who is the first user? | DECIDED (F7) | Developers and power users, local only, own key or local model | PLAN §Users |
| Q2 | Mainstream hosted option? | DECIDED | Yes, after the MVP. Designed for, not built | ADR-0008 |
| Q3 | Licence | DECIDED | Apache-2.0 | ADR-0001 |
| Q4 | Which platform first? | DECIDED (F1, amended) | Linux first on this Ubuntu 24.04 box. The box runs GNOME Wayland, so Wayland via portals is first, not X11 as F1 recommended. Then X11, Windows, macOS | ADR-0003 |
| Q5 | How do any models click accurately? | DECIDED (F2) | Pixel coordinates by default. Marks mode via the accessibility tree is optional and arrives with the perception layer | ADR-0004, SLICES P2 |
| Q6 | Voice in the MVP? | DECIDED (F3) | No. Typing first, local push-to-talk next | SLICES P3 |
| Q7 | Stack | DECIDED (F4) | Rust core, Tauri shell, thin web UI | ADR-0002 |
| Q8 | Build or fork? | DECIDED (F5), survey done | Thin new core, borrow patterns. Survey below found one close overlap (trycua/cua Cua Driver); evaluating it as a backend or dependency is now an open question, Q31 | QUESTIONS §Survey |
| Q9 | Safety strictness | DECIDED (F6) | Enforced by the executor, not by the prompt | ADR-0006 |
| Q10 | Make non-vision LLMs work too? | DECIDED | Yes, post-MVP perception layer. MVP keeps the seam | ADR-0004 |
| Q11 | Provider interface | ASSUMED | One OpenAI-compatible chat adapter, covers hosted and Ollama | ADR-0005 |
| Q12 | Models with no tool calling | ASSUMED | JSON-in-text fallback with schema validation | ADR-0005 |
| Q13 | Entities and identity | ASSUMED | Session, Step, Action, Observation. Session and step IDs are ULIDs. Element IDs exist only per observation and are never reused across observations | PLAN §Implementation |
| Q14 | Where state lives | ASSUMED | Human-readable JSONL trace per session under the XDG data directory. Frames not stored unless `--keep-frames` | ADR-0008 |
| Q15 | Concurrent sessions | ASSUMED | One at a time. A second start is rejected, not queued | PLAN §Implementation |
| Q16 | Interfaces share a write path? | ASSUMED | Yes. CLI and UI are clients of the one daemon API | ADR-0002 |
| Q17 | Failure behaviour | ASSUMED | Retry provider errors twice, re-prompt invalid actions twice, then halt with a report. Exit codes 0, 1, 2, 3 | PLAN §Implementation |
| Q18 | Secrets and sensitive data | ASSUMED | Keys in the Secret Service keyring, never logged. Screenshots go only to the chosen provider and the user is warned | ADR-0008 |
| Q19 | Versioning | ASSUMED | `/v1` API path and integer `version` in config and trace files | PLAN §Implementation |
| Q20 | Dependency licences | ASSUMED | Permissive or weak copyleft only in the core. Detector models checked before adoption | ADR-0001 |
| Q21 | Runtime | ASSUMED | Per-user daemon in the desktop session, started on demand, Unix socket only | ADR-0002 |
| Q22 | Success measures | ASSUMED | 7 of 10 suite tasks pass on the reference model. Per-step overhead outside the model at most 500 ms. Stop within 1 s | PLAN §Assumed |
| Q23 | Does portal consent persist on GNOME 46? | ASSUMED | Yes via restore tokens. Verified first, in V1 | SLICES V1 |
| Q24 | Overlays and annotations | ASSUMED | Out of the MVP. GNOME Wayland gives clients no always-on-top | PLAN §Scope |
| Q25 | Detect user mouse takeover | ASSUMED | Not on Wayland. Explicit stop only | ADR-0006 |
| Q26 | Per-app allowlist | DEFERRED | Wayland has no active-window API. Revisit with the accessibility tree | n/a |
| Q27 | Hosted architecture | DEFERRED | Cloud desktop or relay to a user machine, accounts, billing. Needs its own plan | ADR-0008 |
| Q28 | Telemetry | ASSUMED | None | ADR-0008 |
| Q29 | X11 support | ASSUMED | Small backend after the loop works, also the fallback if Wayland consent fails | SLICES V5 |
| Q31 | Build our own Linux/Windows/macOS backends, or depend on or contribute to `cua-driver` (MIT, Rust)? | DECIDED, evaluation done | Finish V1 on our own backend (done), then evaluate cua-driver (KIL-10, done). Own Linux backend (done). Windows spike done (KIL-37): recommend an adapter over `cua-driver` for Windows, awaiting the user's decision. See §Cua Driver evaluation and §Windows adapter spike | QUESTIONS §Survey |
| Q30 | Name | ASSUMED | `kilat` (Malay for lightning), renamed from the earlier working title | PLAN |

## Coverage

| Category | Covered by |
|----------|-----------|
| Primary user and actors | Q1, Q2, Q25 |
| Scope boundary | Q4, Q6, Q10, Q24, Q26 |
| Data model and identity | Q13 |
| State and storage | Q14 |
| Concurrency and conflict | Q15 |
| Interfaces and contracts | Q16, Q5 |
| Failure behaviour | Q17 |
| External dependencies | Q3, Q11, Q12, Q20, Q23 |
| Runtime and deployment | Q21, Q27 |
| Measurable success | Q22 |
| Security and secrets | Q9, Q18, Q28 |
| Versioning and migration | Q19 |

## Survey (KIL-1, 2026-12-28)

Facts from the GitHub API and README text on the date above, plus web search where noted. Licences are the repo-level
SPDX tags unless stated; nothing here was run.

| Project | Licence | State | Platforms | Relevance to Kilat |
|---|---|---|---|---|
| trycua/cua (Cua Driver) | MIT | Active, pushed 2026-12-28, Rust | macOS, Windows, Linux incl. GNOME Wayland | **Closest overlap.** Rust crates per platform (`platform-linux`, `platform-windows`, `platform-macos`), a `cua-perception` crate, AT-SPI element coordinates, and a GNOME Shell helper extension that supplies window geometry, window activation, keyboard layout state, capture and an on-screen agent cursor. Exposes tools over CLI and MCP and also sells a hosted macOS cloud. |
| simular-ai/Agent-S | Apache-2.0 | Active, pushed 2026-12-26 | macOS and Windows apps, Linux badge | Pattern worth copying: a main planning model plus a separate grounding model (UI-TARS-1.5-7B) that turns "click the Save button" into coordinates. Directly informs the model-agnostic and perception-layer plans. |
| bytedance/UI-TARS-desktop | Apache-2.0 | **Archived**, last push 2026-10-09 | Windows and macOS | Not a base. Useful only as a source of ideas and for the UI-TARS grounding models. |
| openinterpreter/openinterpreter | Apache-2.0 | Active, Rust rewrite | macOS, Linux, Windows | A terminal and desktop agent with sandboxing and provider choice. Not a GUI-control backend. Older reports of AGPL refer to the previous Python version; the repo tag now says Apache-2.0. |
| anthropics/claude-quickstarts (computer-use demo) | MIT | Active | Docker with X11 and xdotool | Reference loop and tool schema only. X11, so it does not help with Wayland. |
| microsoft/OmniParser | CC-BY-4.0 (repo) | Active | n/a | Licence trap for the perception layer: the model card reports the original `icon_detect` weights as AGPL-3.0 and `icon_detect_v3` and `icon_caption` as MIT. Verify per-folder LICENSE files before adopting any weights (ADR-0001). |
| browser-use/browser-use | MIT | Active | Browser only | Out of scope (browser, not desktop), but a good reference for the agent loop and action vocabulary. |

**What this changes**
- Cua Driver already does several things Kilat marked out of MVP scope on GNOME Wayland (agent cursor overlay, active
  window and per-window geometry, keyboard layout awareness), by shipping a small GNOME Shell extension. That needs
  the user to install an extension, which is a heavier ask than our portal-only path, but it unlocks Q24 and Q26.
- Its licence (MIT) is compatible with Apache-2.0 (ADR-0001), so depending on or borrowing its crates is allowed.
- Open decision: Q31. Kilat's differentiators remain the model-agnostic loop, the safety gate, the vision layer for
  text-only models and the hosted path, not the OS backends.

### Cua Driver evaluation (KIL-10, 2026-12-28)

Method: read the repo (shallow clone of trycua/cua, `libs/cua-driver`) and its docs. **Not built or run**, so claims about
behaviour are from its documentation and code layout, not from trying it.

**Findings**
- Large and fast-moving: a 14-crate Rust workspace of about 478,000 lines at version 0.87.0, MIT. Backends for macOS,
  Windows, Linux X11 (including real Xorg paths), KDE/KWin, wlroots/sway, niri, Hyprland and GNOME/Mutter.
- Its CI accepts a full test matrix on headless GNOME 46 and KDE 6.6, the same style of environment as our `testenv/`.
  Real-login GNOME runs are not yet accepted by their own notes.
- Linux Wayland input goes through the RemoteDesktop portal and libei, like ours. On GNOME it adds a small Shell
  extension (installed per user, needs a re-login to load) for window geometry, window activation, keyboard layout state,
  capture and an agent cursor. It also reads AT-SPI for element positions.
- It is meant to be used from outside: an MCP server (`cua-driver mcp`), a CLI, and Python, TypeScript and Swift SDKs.
  Tools are coarse (`apps`, `computer`, `browser`), so a thin adapter is plausible.
- Perception is an opt-in separate-process extension (`cua-perception`, ONNX) kept apart from the MIT driver for
  licensing, because its OmniParser detector is **AGPL-3.0-only**. Their notes warn that hosting it as a service can
  trigger the AGPL network-use clause. This confirms ADR-0001's rule and matters for the hosted option.

**Recommendation (needs your agreement before any plan change)**
1. Do not link its crates into Kilat. The size and release pace make that a heavy, brittle dependency.
2. Keep our own small Linux backend for the MVP and for the headless test environment. It already works, and the
   loop, safety gate, any-model support and vision layer are Kilat's own value.
3. Make Windows and macOS (V6, V7) start with a one-day spike on a `CuaDriver` adapter behind our `Computer` trait that
   talks to `cua-driver mcp` over stdio (a process boundary keeps MIT and Apache-2.0 cleanly separate). If the adapter
   gives acceptable latency and install friction, V6 and V7 become adapter slices instead of native ports.
4. Do not adopt the OmniParser detector. For the vision layer use permissively licensed models only, and copy their
   pattern of an optional, separately installed perception worker.
5. Revisit the GNOME Shell helper idea for overlays and per-app rules (Q24, Q26) only after the adapter spike, since
   they already solved it.

**Risks of the adapter route:** a fourth-party release cadence (0.87 and rising), a contract we do not control, an
extra install step on GNOME, and screenshots passing through another process. **Open:** none of this is tested; the
spike in step 3 is what tests it.

### Windows adapter spike (KIL-37, 2026-12-30)

Method: cua-driver 0.89.0 (pre-release, MIT, x86_64 CLI zip, sha256 checked against the release's `SHA256SUMS`) run inside the
Windows 11 VM (`docs/vm-testing.md`). Driven through its CLI `call` (one process per tool call), **not** through `cua-driver
mcp` over stdio, so the adapter itself is unwritten. Script: `testenv/win_cua_spike.ps1`.

**Result:** launched the Windows Calculator, read its UI Automation tree, and clicked Clear, 1, 7, ×, 2, 3, = by element.
The display read "391". No pointer movement on the screen (background UIA invoke).

| Call | Time | Note |
|---|---|---|
| Full-desktop screenshot (1280x800 PNG) | about 100 ms | includes starting the process and the pipe round trip |
| `get_window_state` (screenshot + 42-element tree) | 0.4 to 0.5 s | UIA walk was 423 ms of it |
| Element click | 45 to 75 ms one-shot; 150 to 670 ms in a named session | PowerShell JSON handling is part of this; not isolated |

**Findings**
- The daemon only accepts callers from the same desktop session: from SSH (session 0) it logs "connection rejected before
  request parsing" and `doctor` warns that window tools return nothing. A Kilat adapter has to run in the user's session,
  which our daemon does anyway.
- Element tokens belong to the session that read them. A one-shot `call` is its own session, so the first attempt got
  `stale_element_token` while the click looked like it returned fast. The adapter must keep one session (the MCP stdio
  process, or the `session` argument).
- Telemetry is on by default (`telemetry disable`, `CUA_TELEMETRY=0` or `DO_NOT_TRACK=1`). An adapter must set it off.
- It gives, in one binary, what we planned as three Windows cards: capture, input and the UIA element tree (KIL-38, KIL-39 and
  the Windows half of ADR-0009's element list).

**Recommendation (Jian decides):** adopt the adapter for Windows: a `CuaDriver` implementation of `Computer` that spawns
`cua-driver mcp`, pinned to a release and with telemetry off. Keep our own backend as the fallback if its release pace or
session rules bite. **Not tested:** pixel clicks, typing and keys, scroll and drag, DPI above 100%, other apps, the MCP
stdio path, install friction on a real PC (18 MB zip, unsigned for Windows), and the safety gate's view of background clicks.

