# ADR-0010: Hosted option starts as a cloud desktop that runs the unchanged daemon

- Status: Proposed
- Date: 2026-12-30
- Deciders: Jian

## Context

ADR-0008 kept a hosted option open for mainstream users who will not install anything or bring a key. Three shapes
were considered (spike KIL-55): a cloud desktop, a relay that lets a hosted loop drive the user's own machine, and a
hybrid (a model gateway with a local loop). Safety and Stop live next to the `Computer` (ADR-0006), keys are
write-only in the daemon (docs/api.md), and the daemon is the one write path for every client (ADR-0002).

## Decision

1. The first hosted shape is a cloud desktop: a per-session Linux sandbox (Xvfb, a window manager, the X11 backend,
   `kilat daemon`, noVNC) that Kilat drives locally. The loop, the safety gate and Stop run inside it, exactly as today.
2. A separate control plane (not in the core crates) authenticates the user, starts and destroys sandboxes, and proxies
   `/v1` and its event stream over TLS. `/v1` itself does not change; only the transport and auth in front of it are new.
   No remote `Computer` backend is built in this step.
3. Model access in hosted mode goes through a metered gateway that speaks the OpenAI-compatible API (ADR-0005). Provider
   keys live only on the gateway. The sandbox holds a short-lived, per-session, spend-capped token. Bring-your-own-key stays an option.
4. Hosted accounts carry an explicit privacy notice and retention rules (VM and frames deleted at session end; trace
   without screenshots kept 30 days). The local build keeps no account and no telemetry (ADR-0008).
5. A relay to the user's own machine, and cloud Windows or macOS desktops, are out of scope until the cloud desktop
   shows demand. If built, the relay is a remote `Computer` whose connector halts itself on a lost heartbeat.
6. The hosted service is built from permissive or separately-run components only (ADR-0001).

## Alternatives considered

| Option | Why not (now) |
|--------|---------------|
| Relay to the user's machine first | Largest privacy exposure, needs a privileged connector per OS, Stop depends on the network |
| Remote `Computer` backend for the cloud desktop | Moves the loop away from the screen for no gain and splits the safety gate from the executor |
| Use a managed sandbox vendor as the product | Fine for the prototype; lock-in and margin make it a poor long-term base. Keep it behind our own sandbox interface |
| Cloud Windows and macOS | Windows multi-tenant client licensing is restricted to qualifying Enterprise subscriptions; macOS needs Apple hardware, two VMs per machine |
| Hosted-only, no BYOK | Excludes power users and makes our cost the only path |

## Consequences

The ADR-0008 promise holds without touching the core: the new work is an image, a proxy, auth, a gateway and billing.
Cloud desktops fail on sites that block datacentre IPs, and logins inside our VM are a privacy burden, so H1 stores
none. Containers are not a tenant boundary; the prototype is for trusted testers and real multi-tenant use needs
microVMs (Firecracker on KVM). Token cost, not compute, will dominate unit economics. Open product decisions
(business model, brand, regions) are in the KIL-55 plan and need the owner before any spend.
