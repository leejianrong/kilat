# ADR-0001: Release under Apache-2.0 and keep the core free of strong copyleft

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

The project is open source first and is meant to grow a hosted commercial option later (ADR-0008). The licence has to
allow both, and the dependency set has to stay compatible with it. The perception layer will want pre-trained UI
detection and OCR models whose licences vary.

## Decision

The project is licensed Apache-2.0. Every source file carries the standard header and the repo has `LICENSE` and `NOTICE`.
Core crates may depend only on permissive or weak-copyleft code (MIT, Apache-2.0, BSD, MPL, LGPL used dynamically).
GPL and AGPL code and model weights are not linked into or shipped with the core. Any model adopted for the
perception layer needs a recorded licence check first.

## Alternatives considered

| Option | Why not |
|--------|---------|
| MIT | No explicit patent grant, which matters for a project others will build a service on |
| AGPL | Would deter the hosted and commercial path and many contributors |
| Dual licence | Needs a contributor agreement and legal overhead the project does not need yet |

## Consequences

Anyone can build a competing hosted service on it, so the project's edge has to be quality and community, not
licence. Some strong detector models may be off limits, and we may need to train or substitute. A dependency audit
runs in CI.
