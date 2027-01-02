# ADR-0009: Text perception: element list from the accessibility tree, with OCR fallback

- Status: Accepted (Jian, 2027-01-02), text-first amendment below
- Date: 2026-12-30
- Deciders: Jian

## Context

ADR-0004 names a `Perceiver` and element-ID targets but neither exists in code: `agent.rs` builds the observation
text and attaches a JPEG itself. Models with no vision, and weak vision models that click badly from pixels, need the
screen as text with handles they can name. UI structure is available from AT-SPI (Linux), UI Automation (Windows) and
AX (macOS), but not for canvases, some Electron apps or remote desktops. On Wayland, AT-SPI cannot give reliable screen
coordinates (clients do not know their window position), and Kilat's portal path has no window geometry. ADR-0001
requires a licence check on any model, and the original OmniParser detector weights are AGPL-3.0.

## Decision

1. Add a `Perceiver` trait in the core: `observe(computer) -> Observation`, where `Observation` holds an optional
   `Frame`, optional text and a list of `Element { id, role, name, bounds, state, source }`. Bounds are in frame pixels,
   so the existing `Scale` applies. The loop uses only this trait. The current behaviour becomes `ScreenshotPerceiver`.
2. `TreePerceiver` reads the platform tree (AT-SPI via the `atspi` crate first; UIA and AX later), keeps visible and
   actionable elements up to a cap, and renders one line per element: `[id] role "name" state`. Where the tree is empty or
   thin, OCR (RapidOCR/PaddleOCR ONNX models) adds text elements. A UI-element detector is optional and only
   `icon_detect_v3` (MIT) may be used.
3. Ids are small integers, unique within a session (a counter that does not reset) and valid only for the latest
   observation. `click`, `type` and `scroll` accept `id` as an alternative to `x,y`; exactly one is required. The executor
   resolves an id to the element centre in the stored observation. An unknown or stale id is a normal rejected action:
   the model gets a short complaint and the new list.
4. Mode follows the provider's declared vision support: text-only, or hybrid (list plus screenshot, with optional
   numbered marks matching the ids). Pixel actions stay available in every mode.
5. Wayland coordinates are decided by a spike before the first slice ships: a GNOME Shell helper for window origin,
   OCR anchoring, or the AT-SPI `Action` interface without coordinates.
6. Every model or crate added gets a recorded licence line (file path and hash) in NOTICE. Original OmniParser
   `icon_detect` weights and any Ultralytics-derived model are not allowed.

## Amendment 2027-01-02: text first

Jian's direction: a text-only LLM must be able to navigate well, so the screen-as-text path is the main path, not an
add-on for weak vision models.

7. **Text-first.** Mode `text` (no image sent) is the target. The element list, the OCR text and a region map carry
   everything a model needs to act; the screenshot becomes optional (`hybrid`, with numbered marks) for vision models.
8. **OCR and detector run on CPU, in the Kilat binary.** RapidOCR (PP-OCR ONNX) and `icon_detect_v3` (MIT) through the
   `ort` crate, no GPU and no Python at run time. D0 measured about 2 s per frame at 4 threads and about 2 GB, 87% detector
   recall; those are the numbers to keep or beat. Weights are downloaded on first use and checked by sha256.
9. **Regions.** Elements are grouped into regions (menu bar, sidebar, dialog, content). The model may `focus` a region and
   then sees only that crop's elements at full detail. Lists follow AXI rules: four fields per row, a cap with a count
   and the way to see more, explicit zeros. First cut (KIL-112): regions come from position only (top strip, left column,
   main area, bottom strip); a detector box holding text is a named button, one without is an icon, the rest is text.
   `focus` comes with the wiring (KIL-113).
10. **First check without spend.** Haiku with the image withheld (`make vm-haiku`, text-only) is the gate before any
   OpenRouter run. Success is measured as the pass rate of the same model with text only against with vision on the hard suite.

## Alternatives considered

| Option | Why not |
|--------|---------|
| Screenshot plus an external grounding model (Agent-S style) | Needs a second vision model, so it does not help a no-vision endpoint |
| OmniParser as the only source | Pixel-only, heavy, and the original weights are AGPL; keep as an optional extra |
| Accessibility tree only | ADR-0004 already rejects it: canvases, remote desktops, unlabelled widgets |
| Depend on Cua Driver (MIT) for perception | Large, fast-moving, coarse tools; revisit if our AT-SPI work stalls (Q31) |
| Element ids stable across observations | Needs identity tracking that trees rarely support; per-observation ids are enough |

## Consequences

The loop changes once (use the trait, accept id targets); backends and providers do not change. Text mode costs
roughly the same tokens as an image on simple apps and more on big pages, so caps are needed. Linux Wayland coordinates
may force a user-installed extension, which is a heavier ask than the portal-only path. Element names come from the
screen and are untrusted, so the safety gate must keep judging actions, not labels. OCR and detector models add
install size and are optional features. Success is measured on the four-app suite across screenshot, text and hybrid
modes before text mode loses its experimental label.
