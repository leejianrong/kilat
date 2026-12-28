# ADR-0008: Local-first MVP that keeps a path open to a hosted option

- Status: Accepted
- Date: 2026-12-27
- Deciders: Jian

## Context

The first users are developers who run it on their own machine. The longer goal is a hosted option for mainstream
users who will not bring API keys or run a daemon. The agent sees everything on screen, so privacy is the main trust issue.

## Decision

For the MVP: everything runs locally, there is no telemetry, no account and no network listener. Keys live in the OS
keyring. Session traces are human-readable JSONL in the XDG data directory, and frames are stored only with `--keep-frames`.

To keep hosting possible, the core stays headless and API-driven (ADR-0002) and drives machines through `Computer`
(ADR-0004), so a cloud desktop or a relay to a user's machine is a new backend rather than a rewrite. Hosted
architecture, accounts, billing and multi-tenant isolation are deferred to their own plan after the MVP.

## Alternatives considered

| Option | Why not |
|--------|---------|
| Build the hosted service alongside the MVP | Doubles scope before the core loop is proven |
| Ignore hosting until later | Risks baking local assumptions into the core |
| Opt-out telemetry | Contradicts the privacy position before there is any trust |

## Consequences

The MVP asks nothing of users but a model endpoint. Some hosted concerns (auth, quotas, sandbox images) will arrive
late and may force API changes, which the `/v1` versioning absorbs. There is no usage data, so quality is judged
only from the eval suite and user reports.
