# KIL-54: perception layer so text-only models can use a UI

Planning only. Nothing was run, installed or downloaded. Facts marked (unverified) came from search snippets or memory, not from a page I opened.

## Where the code is today
- `Perceiver` is in ADR-0004, PLAN S4 and SLICES P1/P2, but **there is no `Perceiver` trait in `crates/core` yet** (grep finds nothing). `agent.rs` builds the observation itself: `observation_text()` plus one JPEG per turn, and `FRAMES_KEPT` drops old frames.
- `Computer` has `capture() -> Frame` and `perform(InputAction)` in real screen pixels. `Action` (action.rs) carries `x,y` in screenshot pixels and `Scale::to_screen` maps them. ADR-0004 already says a target may name an element ID that the executor resolves from the observation that produced it. So the design is decided; the work is the trait, the sources and the id resolution.

## 1. Sources of UI structure
| Platform | API / crate | What you get | Gaps |
|---|---|---|---|
| Linux | AT-SPI over D-Bus. Rust: [`atspi`](https://github.com/odilia-app/atspi) (Odilia, async, zbus, Apache-2.0 OR MIT) | role, name, description, states, children, `Component.get_extents`, `Action` interface (do_action without moving the pointer), `Text` and `Value` | See Wayland below. Needs the a11y bus and toolkit a11y on. |
| Windows | UI Automation. [`uiautomation`](https://docs.rs/crate/uiautomation) (Apache-2.0) or the `windows` crate (MIT/Apache) | ControlType, Name, AutomationId, BoundingRectangle, patterns (Invoke, Value), IsOffscreen | Custom-drawn and game UIs. |
| macOS | AX. [`axuielement`](https://docs.rs/crate/axuielement/latest) (Apache-2.0 OR MIT), [`objc2-accessibility`](https://docs.rs/crate/objc2-accessibility/0.3.0/source/Cargo.toml) (Zlib OR Apache-2.0 OR MIT) | AXRole, AXTitle, AXFrame, AXPress, AXValue | User must grant Accessibility permission (TCC). |

Linux specifics:
- **Wayland coordinates are the main problem.** Clients cannot know their window position, so screen-relative extents are unreliable. GTK4 returns window-relative values or errors, window frames read 0,0, popovers misplaced ([GNOME magnifier patch](https://git.centos.org/rpms/gnome-shell/blob/c9/f/SOURCES/0001-magnifier-Request-window-relative-coordinates-for-fo.patch), [gtk#5896](https://gitlab.gnome.org/GNOME/gtk/-/issues/5896), [gtk#6343](https://gitlab.gnome.org/GNOME/gtk/-/issues/6343), [at-spi2-core#72](https://gitlab.gnome.org/GNOME/at-spi2-core/-/issues/72)). Tools such as Accerciser query window-relative extents and add the window origin. Kilat's portal-only path has no window origin. Options: (a) a small GNOME Shell extension for window geometry (what [Cua Driver](QUESTIONS.md) does), (b) anchor each window by matching AT-SPI text names to OCR boxes in the frame, (c) skip coordinates and use the AT-SPI `Action` interface where it exists. X11 gives true screen coordinates.
- GTK4 and Qt expose good trees (GNOME Calculator, Files, Settings are GTK4/libadwaita; the suite's `check` already reads the Calculator through AT-SPI). Firefox exposes its page DOM tree. Electron and Chromium build the tree only when they see an assistive tech or `--force-renderer-accessibility`; behaviour varies by version ([Chromium notes](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/accessibility/overview.md), [VS Code issue](https://github.com/microsoft/vscode/issues/84833)). Kilat can set the GNOME `toolkit-accessibility` key and the env var, but cannot force it on an already running app.
- Gaps everywhere: canvases, games, remote desktops, custom widgets with no name, stale or huge trees (browser pages), wrong bounds.

## 2. Pixel fallbacks
| Tool | Role | Licence | Offline | Rust | Notes |
|---|---|---|---|---|---|
| Tesseract (+Leptonica) | OCR | Apache-2.0 / BSD-2 ([repo](https://github.com/tesseract-ocr/tesseract)); traineddata licence not stated there, tessdata is Apache-2.0 (unverified) | yes | `leptess`/`tesseract` bindings need a C library at build | Fine on documents, weaker on small UI text. System library packaging cost. |
| PaddleOCR models via RapidOCR | OCR | Apache-2.0, ONNX models redistributed under the same terms ([RapidOCR](https://github.com/RapidAI/RapidOCR)) | yes | ONNX Runtime through `ort`, or crates `oar-ocr`, `paddle-ocr-rs` (crate licences unverified) | Best accuracy for the cost. Default Chinese+English models. |
| `ocrs` | OCR | Apache-2.0 OR MIT code ([repo](https://github.com/robertknight/ocrs)); model licence is in ocrs-models, not checked | yes after model download | pure Rust (rten) | "Early preview", Latin only, more errors than commercial engines. |
| OmniParser `icon_detect_v3` + `icon_caption` | UI element detector + captioner | **v3 MIT, icon_caption MIT** ([model card](https://huggingface.co/microsoft/OmniParser-v2.0)) | yes | no; ONNX export needed | Original `icon_detect` is **AGPL-3.0** (YOLOv8/Ultralytics). Repo page tags CC-BY-4.0 and MIT inconsistently ([repo](https://github.com/microsoft/OmniParser)). Community ONNX/MLX conversions of the old weights stay AGPL. Caption model (Florence-2) is heavy on CPU. |
| Cua `cua-perception` | AT-SPI + perception crate | MIT ([survey in QUESTIONS.md](QUESTIONS.md)) | yes | Rust | Possible borrow, not read in detail. |

**Licence blockers:** the original OmniParser `icon_detect` weights and anything derived from Ultralytics YOLO (AGPL-3.0). Anything else shortlisted is permissive. No weight may be adopted until the per-folder LICENSE file is read and recorded (ADR-0001 rule).

## 3. Prior art for presenting elements
- [Playwright MCP](https://github.com/microsoft/playwright-mcp) (Apache-2.0): an accessibility snapshot as indented lines `- role "name"`, optional `[box=x,y,w,h]`; actions take a `target` ref from the snapshot. Text only, works for non-vision models.
- [Set-of-Mark](https://arxiv.org/abs/2310.11441): numbered boxes drawn on the image; numbers are hard for the model to "say" without the image, so they act as clean handles. Helps vision models that click badly.
- browser-use and OmniParser use the same idea: an indexed list (`[12] button "Save"`) plus click-by-index (browser-use format from memory, unverified).
- What helps weak models: short integer ids, one element per line, role and name first, only visible and actionable elements, a cap on count, reading order, no nested JSON, and an error message that says what to do when an id is wrong. Re-numbering each observation is fine because the model only uses the latest list.

## 4. Design (details in adr-draft.md)
- Add the `Perceiver` trait: `observe(&mut self, computer, ctx) -> Observation`. `Observation { frame: Option<Frame>, text: Option<String>, elements: Vec<Element> }`. `Element { id: u16, role, name, bounds (frame px), state flags, source: Tree|Ocr|Detector }`.
- Implementations: `ScreenshotPerceiver` (today's behaviour), `TreePerceiver` (AT-SPI/UIA/AX + OCR/detector merge), `HybridPerceiver` (tree text plus screenshot, optional marks).
- Mode comes from provider config (`vision: true|false`), default `hybrid` when vision, `text` otherwise.
- Calculator example in text mode:
```
Screen 1280x800. Window "Calculator" (focused).
[1] button "Delete" [2] button "Clear"
[3] button "7"  [4] button "8"  [5] button "9"  [6] button "÷"
[7] button "4"  [8] button "5"  [9] button "6"  [10] button "×"
[11] button "1" [12] button "2" [13] button "3" [14] button "−"
[15] button "0" [16] button "." [17] button "="  [18] button "+"
[19] label "Result" value "0"
```
- Actions: `click {id}` / `type {id?, text}` / `scroll {id, steps}` next to the existing x,y forms; exactly one of id or x,y. Executor resolves id to the centre of the bounds in the stored observation, then through the existing `Scale`. On AT-SPI sources with a default action, optionally invoke it instead of clicking (later).
- Stale ids: the executor keeps only the latest observation. An unknown id returns the usual "complaint, ask again" path. Before acting it may re-read the element (role, name, bounds near-equal) and refuse if changed ("element 14 changed, new list follows"). Ids are not reused across observations in a session (counter keeps going) so an old id is always detectably wrong.
- Token cost (estimates, not measured): ~12 tokens per line. Calculator ~25 elements, ~350 tokens. Settings or Files ~60-120 elements, ~1-1.5k. Firefox page: cap at 150 elements, ~2k. A 1280x800 screenshot is roughly 1.2-1.5k image tokens on typical vision models. So text is similar or cheaper on simple apps, and needs trimming (visible only, interactive roles, dedupe, cap) on pages. Send a diff note ("changed since last: ...") later only if measurements show need.
- Hybrid: text list plus the downscaled screenshot with optional numbered marks that match the list ids. Fall back to pure screenshot and pixel actions when the tree is empty (fewer than N useful elements), with a note in the prompt.

## 5. Measurement plan (suite-apps.json, not to be run now)
Tasks: calculator, files, settings, firefox. Run in the KVM VM (docs/vm-testing.md), not on the desktop.
- Arms: A screenshot only (today), B text only (tree), C text + OCR/detector, D hybrid, E hybrid with marks. Models: one strong vision model, one weak or small vision model, one text-only model (A is skipped for it).
- 10 runs per task per arm per model, fixed temperature, same step budget (e.g. 15).
- Metrics: success by the suite `check`; steps; input and output tokens per run and per step; observation tokens; wall time; failed actions (bad id, stale id, off-target click); cost.
- Also record per-task tree coverage: elements found, share with usable bounds, OCR-only share.
- Report as a table per model with success rate and median tokens. Decision rule: text-only passes at least 3 of 4 tasks at 70% or better, else keep text mode marked experimental.
- Cheap pre-checks without any model: dump tree for each suite app in the container and count elements with name and bounds; check the Calculator keys are all present.

## Recommendation
Build the tree path first (Linux AT-SPI, GNOME, then X11), behind the new `Perceiver` trait, text-only mode and hybrid mode, with id-addressed actions. Defer OCR to slice 3 (RapidOCR/PaddleOCR ONNX via `ort`) and the detector to last (OmniParser `icon_detect_v3` only, after a LICENSE check; probably skip until measurements show it is needed). Decide the Wayland coordinate source with a one-day spike in the container before slice 1 commits to it. Windows and macOS follow the same trait later.

## Risks
- Wayland extents (above). Highest risk; could force a Shell extension.
- Electron and Chromium apps with no tree: OCR becomes the only source and ids point at text boxes only.
- Big trees (browser pages) blow the token budget; need caps and scrolling hints.
- Names missing or duplicated (e.g. icon buttons); the model clicks the wrong "Close".
- Prompt-injection: element names are untrusted text from the screen; the safety gate (ADR-0006) must still judge the action, not the label.
- OCR/detector add install size and CPU; keep them optional features.
- Licence drift: model repos change files and tags; record hashes in NOTICE.

## Licence table
| Item | Licence | Verdict |
|---|---|---|
| atspi, atspi-proxies/connection | Apache-2.0 OR MIT | OK |
| uiautomation | Apache-2.0 | OK |
| axuielement | Apache-2.0 OR MIT | OK |
| objc2-accessibility | Zlib OR Apache-2.0 OR MIT | OK |
| Tesseract, Leptonica | Apache-2.0, BSD-2 | OK; traineddata licence to confirm |
| RapidOCR code + PaddleOCR ONNX models | Apache-2.0 | OK; record model hashes |
| ocrs | Apache-2.0 OR MIT; model licence unchecked | Check ocrs-models first |
| OmniParser icon_detect_v3, icon_caption | MIT | OK after reading each LICENSE file |
| OmniParser original icon_detect, YOLOv8/11 and Ultralytics code or conversions | AGPL-3.0 | **Blocked** (ADR-0001) |
| ONNX Runtime / `ort` | MIT / Apache-2.0 (unverified) | Check at adoption |


---

## Proposed build slices


**PS0: Wayland coordinate spike** (1 day, no product code). In the headless GNOME container, dump the AT-SPI tree for the four suite apps with `atspi` and compare `get_extents` (screen and window coord types) with a screenshot.
Demo: a note saying which source of window origin works for GTK4, Firefox and Settings, and which slices need an extension.
Test: a script in `testenv/` that prints element count, share with sane bounds, and fails under a threshold.

**PS0 result (2026-12-30, GNOME Wayland VM, `testenv/atspi_extents.py`).** Window-relative extents are usable: Calculator, Files and Firefox report boxes that land on the real buttons within about 4 px (sampled at the centre of four Calculator buttons). Screen extents are not: every showing element in Calculator (96) and Files (261) reports origin 0,0. So id-based clicks need the window origin from another source (portal window screencast, a Shell extension, or screenshot matching), still untested and to be decided before PS1. Open: Settings never appeared in the tree in 10 s; Firefox exposed 48 of 215 elements as showing and its screen values were not uniformly 0,0; HiDPI untested (KIL-58).

**PS1: `Perceiver` trait and id actions with a fake tree.** Add the trait, `Observation`/`Element`, `ScreenshotPerceiver` (current behaviour), and `id` targets in `Action` resolved by the executor. Stale or unknown id is a complaint turn.
Demo: the existing fake-provider loop test clicks a fake "7" button by id and the trace shows the resolved pixel.
Test: unit tests for resolve, unknown id, id plus x,y rejected, and unchanged screenshot behaviour.

**PS2: AT-SPI `TreePerceiver` (Linux), text-only mode.** `atspi` crate, visible and actionable filter, cap, render `[id] role "name" state`; provider flag `vision=false` skips the image.
Demo: a text-only model completes the Calculator task (17 x 23 = 391) in the container; `kilat probe --tree` prints the list.
Test: container test asserts the Calculator list contains buttons 0-9, `=` and a result label; golden-file test of the renderer; token count logged per step.

**PS3: OCR fallback and hybrid mode.** RapidOCR/PaddleOCR ONNX behind an optional feature, used when the tree has fewer than N useful elements; hybrid mode sends list plus screenshot, optional numbered marks (P2). Licence line and model hash added to NOTICE, `make deny` clean.
Demo: Firefox page task works in hybrid mode, and an app with an empty tree shows OCR elements.
Test: OCR on a fixture screenshot returns known strings with sane boxes; marks drawn at the element bounds in a pixel test.

**PS4: Measurement run and Windows/macOS ports.** Run the plan in plan.md section 5 in the KVM VM; then `TreePerceiver` for UIA and AX behind the same trait.
Demo: results table (screenshot, text, hybrid; strong, weak, text-only model) committed to docs; decision on the experimental label.
Test: the suite harness takes `--perceiver` and records tokens and failed-action counts; UIA/AX each get a smoke test on their own runner or VM.

---

## Kilat-owned screen describer ("Kilat Detect"), research 2026-12-30

Decision from Jian: any text-only LLM must work, Kilat ships the vision part itself, hosted for users and with a local build. No local GPU; RunPod GPUs can be rented (ask first). All items below come from web search by research agents; licences and scores are unverified until each model card is read, and no CPU latency was found for any candidate.

**Finding that shapes the design.** GUI grounding models (Holo2, UI-Venus, GUI-Owl, UI-TARS, Qwen3.5/3-VL) take an instruction and return a point or box. They do not list every element. Only OmniParser-style pipelines enumerate. So the describer is two stages:

1. **Enumerate** (cheap, CPU): AT-SPI/UIA tree when it has enough elements, otherwise a detector (`icon_detect_v3`, MIT; never the original AGPL `icon_detect`) plus RapidOCR / PP-OCRv5 (Apache-2.0, ONNX). Output: boxes and text.
2. **Understand** (VLM): captions icons, writes a short screen description, and grounds a target the planner names ("the Save button"). Pixel coordinates come from the screenshot, so the Wayland window-origin problem (PS0) does not apply to this path.

**Candidates (Apache-2.0 or MIT unless noted, scores are ScreenSpot-Pro from cards or papers).** Qwen3.5-2B 54.5, Qwen3-VL-4B 59.5, UI-Venus-1.5-2B 57.7, Holo2-4B 57.2 (from a Thinking base, may emit long reasoning), Holo2-8B 58.9, GUI-Owl-1.5-2B (MIT). Avoid: Holo2-30B/235B (non-commercial), Holo1.5-3B and anything on Qwen2.5-VL-3B/72B (Qwen research licence), original OmniParser `icon_detect` (AGPL). To host for quality: UI-Venus-2 9B/27B (73-74) if its weight licence turns out to be open; not stated in the paper.

**Training data.** Best fit: GroundCUA (MIT, 56K desktop screenshots, 3.56M boxes) and OS-Atlas-data (Apache-2.0 per card; Windows, Linux, macOS). Avoid UGround Data-Box (CC-BY-NC-SA) and ScreenRef (non-commercial). Rico, SeeClick, OmniAct licences not found. Synthetic data is an established approach (OS-Atlas toolkit, GroundGUI): screenshots plus AT-SPI (Linux) or UIA (Windows) boxes, VLM-written labels, a second model to verify. Our PS0 result matters here: AT-SPI boxes on Wayland need a window origin, or Xorg can be used for data generation.

**Cost (estimates, unverified).** RunPod list prices: A100 80GB $2.09-2.19/h, H100 $2.89-4.39/h, L40S $1.09/h, 4090 $0.89/h; serverless is dearer per hour. LoRA pilot on a 2-4B model: about $100-600. First usable model, with several iterations: about $500-3K plus labelling calls. Hosting: about $1.60 per 1,000 screenshots on serverless L40S if one takes 3 s of GPU; an idle always-on L40S is about $785 a month, so serverless wins below roughly 30% utilisation. Cold starts are billed and ranged from seconds to minutes in reports.

**Local CPU.** llama.cpp (MIT, multimodal via mtmd) as a sidecar is the simplest; mistral.rs (MIT) is the Rust-native option. A Qwen2.5-VL-3B Q4 needs about 3.3 GB of RAM. "A few seconds per screenshot" is not proven: the nearest data points are 4-16 s for a 60 MB detector+OCR pipeline (Saccade, per its card) and tens of seconds to minutes for a full VLM, a guess. Benchmark before promising anything.

**Proposed slices.**
- **D0 (free, 1 day), done:** CPU benchmark of `icon_detect_v3` + RapidOCR and a Q4 2B VLM via llama.cpp, on 1080p screenshots. Results below.
- **D1:** `Perceiver` that returns the element list from detector+OCR+VLM, behind the same trait as the tree; works with a second OpenAI-compatible endpoint first. Compare on the app suite: text LLM + describer against a vision LLM alone (needs KIL-49).
- **D2:** data: GroundCUA + OS-Atlas desktop + synthetic Linux set from the container and VM.
- **D3 (spend, ask first):** LoRA pilot on a Qwen3.5/Qwen3-VL 2-4B base, $100-300; score on ScreenSpot-Pro and our own held-out screens.
- **D4:** host it (RunPod serverless, baked image) and ship the GGUF + ONNX local build.

**Verify first:** each base model and dataset licence on its own card; CPU latency; output-format length (50 vs 300 elements); whether describer + text planner beats a vision model alone.

### D0 results (2026-12-30, `bench/`, i7-10700 desktop, 4 threads unless stated)

Method: 4 screenshots at 1920x1080 from the Ubuntu VM on Xorg (Calculator twice, Files, Firefox), AT-SPI ground truth with the window origin from the X server; one warm-up then 3 timed runs per screenshot, run pinned to N cores. See `bench/README.md`. Weights: `icon_detect_v3` (MIT, per its LICENSE file and card; TorchScript, exported by us to ONNX, 221 MB), RapidOCR (Apache-2.0, bundled models), Qwen3-VL-2B Instruct Q4_K_M + Q8 mmproj (Apache-2.0 per the official Qwen GGUF card) via llama.cpp b13808.

| Piece | Setting | Median per screenshot | Peak RSS | Quality |
|---|---|---|---|---|
| RapidOCR | full 1080p frame, 2 / 4 / 8 threads | 1.04 / 0.90 / 0.83 s | 0.55 GB | 86% of on-screen label texts found |
| `icon_detect_v3` ONNX | 1280 px, 4 threads | 3.05 s | 6.0 GB | 87% box recall |
| same | 960 px | 1.63 s (1.84 s low-memory) | 3.6 GB (1.9 GB) | 87% |
| same | 800 px, low-memory, 2 / 4 / 8 threads | 1.73 / 1.18 / 1.10 s | 1.4 GB | 87% |
| same | 640 px | 0.70 s | 1.9 GB | 57% |
| Qwen3-VL-2B Q4 (llama.cpp) | 1080p, 256 output tokens | 138 s total, 68 s image encode | n/m | not scored, output was junk |
| same | about 1,000 image tokens | 2.7-8 s image encode, plus about 35 s model load per process | n/m | not scored |

**Verdict by the rules set beforehand:** detector at 800 px plus OCR = about 2.0 s at 4 threads (2.7 s at 2 threads), under the 3 s line, so **the local tier can be the default** on a machine like this one. Memory is about 2 GB for both with low-memory mode. A typical laptop is slower; treat 2 s as 2-4 s.

**Findings**
- Detector recall is 87% at 800 px and no better at 960 or 1280, so resolution above 800 buys nothing here; 640 loses 30 points. The 87% is measured against AT-SPI boxes that run 4-8 px off, so it probably understates. It returns 50-64 boxes where AT-SPI lists 18-45 interactive elements, so it over-detects by about 1.4-2.8x; precision was not measured and matters for the planner.
- OCR reads on-screen text well (86%, just under the 90% line, misses are fuzzy-match and tiny text) but **58% of named interactive elements have names that are not on screen** (Back, Close, Main Menu, toolbar icons). OCR cannot name them. That is the gap an icon classifier or the tree has to fill, and the strongest argument for training our own icon namer.
- `icon_detect_v3` is a 57M-parameter YOLOv9-E and is slow for CPU. A small detector trained by us (the earlier plan) could be several times faster; this is the number to beat.
- A VLM on CPU is not viable for listing a screen: 68 s to encode a full 1080p frame, minutes to decode a long element list. At about 1,000 image tokens it is 3-8 s plus decoding at roughly 15 tokens per second (inferred, not measured), so it only suits a short question about one named target, not enumeration. The model also needs the process kept alive; a cold start costs about 35 s.
- llama.cpp warns Qwen-VL needs at least 1024 image tokens for grounding, which sets a floor on CPU cost.

**Not measured:** detector precision, a VLM on a named-target question (accuracy and decode speed), laptop CPUs, Windows or macOS screens, themes and HiDPI. Four screenshots is a small sample.

**What this changes in the plan:** D1 builds the local path as detector (800 px) + OCR + tree where present; the icon namer moves up as the missing piece (D2 data feeds it); the CPU VLM is dropped from the local tier except as an optional grounder; the VLM stays a hosted "Detect Pro" tier.
