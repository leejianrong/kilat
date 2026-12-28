# ADR-0004: Separate the computer, the perceiver and the action vocabulary

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

Skydive feeds live audio and video tokens to a natively multimodal model. Arbitrary vision models cannot do that, so
the open version is a screenshot-and-tool-call loop. Two later goals pull on the same design: models with no
vision at all must still work (perception layer), and the machine being driven may one day be a remote desktop
(hosted). Weak vision models also click poorly from raw pixels.

## Decision

Three interfaces in the core:

- `Computer`: capture a frame, perform an input action. One backend per OS and display server, plus a fake for tests.
- `Perceiver`: turn the current screen into an `Observation`. The MVP implementation returns a downscaled screenshot.
  Later implementations return a text element list with stable per-observation element IDs, or a screenshot with
  numbered marks.
- `Action`: click, double-click, right-click, drag, scroll, type, key combo, wait, done, fail. Each carries `intent`
  and `risk`. Pixel targets are the default. A target may instead name an element ID, which the executor resolves
  to coordinates from the observation that produced it.

The agent loop only knows these three. It never touches the OS or the model's wire format directly.

## Alternatives considered

| Option | Why not |
|--------|---------|
| Hard-code screenshot in, pixel action out | Cheapest now, but a rewrite when the perception layer or hosted backend arrives |
| Accessibility tree only | Fails on canvases, games, remote desktops and apps with poor accessibility |
| Stream video or audio to the model | No general vision model accepts it |

## Consequences

The MVP carries a small amount of indirection it does not strictly need. In return, the perception layer is a new
`Perceiver` plus element-ID resolution, with no change to the loop, and a hosted backend is a new `Computer`.
The first version is slower and less fluid than Skydive: latency is bound by one model round trip per step, not by
streaming.
