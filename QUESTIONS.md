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
| Q8 | Build or fork? | DECIDED (F5) | Thin new core, borrow patterns. Survey in V1 step 1, findings to be recorded here | SLICES V1 |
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
| Q30 | Name | ASSUMED | `freefall`, working title | PLAN |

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
