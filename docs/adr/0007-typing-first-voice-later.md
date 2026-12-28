# ADR-0007: Typed tasks first, local push-to-talk voice after the MVP

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

Skydive's voice path streams audio tokens straight into the model. A model-agnostic tool cannot, and the control loop
is what must be proven first.

## Decision

The MVP takes tasks as typed text through the CLI or command bar. Voice comes later as push-to-talk: local
whisper.cpp speech-to-text produces the same task string that typing does. No streaming-while-speaking behaviour is planned.

## Alternatives considered

| Option | Why not |
|--------|---------|
| Voice first | Turn-taking and endpointing are hard and do not de-risk the core loop |
| Cloud speech-to-text | Conflicts with the local-first position |

## Consequences

The MVP cannot feel as fluid as Skydive. Adding voice later needs no change to the loop because it only produces a
task string. Whisper model size and microphone permissions per OS become a later slice (P3).
