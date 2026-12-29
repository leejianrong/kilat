# KIL-55: hosted option for mainstream users (planning spike)

Status: research only, nothing built or bought. Prices are order-of-magnitude, from vendor pages or third-party
summaries read on 2026-12-30; re-check before quoting. Repo facts are from ADR-0002/0004/0006/0008, `docs/api.md`, Q2, Q27.

## What we already have
- The loop runs inside `kilat daemon`; clients (CLI, Tauri app) only talk `/v1` over a Unix socket (ADR-0002).
- The loop sees the machine only through `Computer` (ADR-0004). Safety (risk, verifier, confirm, caps) and Stop live in
  the executor and daemon, never in the model (ADR-0006). The key is write-only and stays in the daemon (`docs/api.md`).
- ADR-0008 promised: hosted is a new backend, not a rewrite. This spike checks that promise.

## 1. Three shapes

| | (a) Cloud desktop | (b) Relay to the user's machine | (c) Hybrid |
|---|---|---|---|
| Runs where | Whole Kilat (daemon + loop + desktop) in a sandbox VM or container; user watches a stream | Loop in our cloud; a small connector on the user's PC captures and injects | Loop local, model via our gateway; or cloud desktop for "safe" tasks, relay for "my files" tasks |
| Crosses the network | User to cloud: task, confirm, stop, video stream. Cloud to model: screenshots | Every screenshot (JPEG, ~100-300 KB) up, every action down, plus the model call | Gateway: screenshots + prompts to us, then on to the model |
| Latency per step | Capture and input are local to the VM (ms). Model call dominates (1-5 s) | Adds one round trip (50-200 ms) each way to a model-dominated step. Fine. Stop path is the risk | Same as local, plus one proxy hop |
| Privacy exposure | Low for the user's own machine (nothing of theirs is there). They must log in to sites inside our VM: credentials and sessions sit on our infra | Highest: our cloud sees the user's real screen | Gateway sees screens in flight; can be stateless and unlogged |
| Cost per hour (infra only) | About $0.02-0.15 for a small Linux VM (E2B list: $0.0504 per vCPU-hour + $0.0162 per GiB-hour, so 2 vCPU/4 GiB is about $0.17; Hetzner CX32 about EUR 0.011) | Near zero compute (no desktop), just the loop and relay | Near zero |
| Model tokens | Dominant cost in all three: about 1-2k image tokens per step, so a 30-step task is 50-150k input tokens, roughly $0.1-1 on frontier models | same | same |
| API fit | Best. Run the unchanged daemon in the VM with the X11 backend; put an authenticated HTTPS proxy where the Unix socket was. No remote `Computer` needed | Needs a remote `Computer` (capture, act over WebSocket) and a connector that is a second, privileged product on each OS. Confirm and Stop must be answered on the user's machine | Smallest change: `base_url` already points at any OpenAI-compatible endpoint (ADR-0005), so a gateway needs no new Kilat code |

Observations:
- Shape (a) is not a remote `Computer`; it is "the daemon lives elsewhere". That keeps the one write path (Q16) and the
  local safety gate. Only transport (Unix socket to TLS) and auth are new.
- Shape (b) is the real remote `Computer`, and it is what mainstream users imagine ("do it on my laptop"), but it needs
  the connector, consent per OS (ADR-0003 portals), and a Stop that works if the network drops (connector must halt
  itself on a missed heartbeat).
- Shape (c)-gateway is the cheapest way to remove "bring your own key", and does not need a cloud desktop at all.

## 2. Building blocks

| Block | Licence | Self-host? | Use for us |
|---|---|---|---|
| [Anthropic computer-use demo](https://github.com/anthropics/claude-quickstarts/tree/main/computer-use-demo) | Repo has its own LICENSE (earlier survey in QUESTIONS says MIT) | Yes (Docker: X11, VNC 5900, noVNC 6080) | Template for the desktop image. README warns it is weakly separated, one session, and recommends allowlisted egress |
| [E2B desktop](https://github.com/e2b-dev/desktop) | Apache-2.0 (SDK and template; Xfce) | SDK yes; the sandbox platform is E2B's (their infra repo is open source separately, not checked) | Fastest managed route for a prototype; vendor lock risk |
| [Scrapybara](https://docs.scrapybara.com/best-practices) | Proprietary SaaS | No | Plans reported at about $29/100 compute-hours; third-party figures, unverified |
| [Daytona](https://pkg.go.dev/github.com/daytonaio/daytona) | AGPL-3.0 reported; a fork claims upstream went private in 2026 (unconfirmed) | Was | Avoid as a dependency (ADR-0001, and unclear future) |
| Browserbase | Proprietary SaaS | No | Browser only; not a desktop. Skip |
| [Cua](https://cua.ai/pricing) | MIT driver (see Q31); cloud is credit-based | Driver yes. Their page says Spaces run on your own machines or your own cloud VMs | Could be a managed backend later; keep behind `Computer` |
| noVNC / TigerVNC / KasmVNC | MPL-2.0 / GPL-2.0 / GPL-2.0 | Yes | noVNC (MPL) is fine as a separate process. GPL servers as separate processes in the image are not linking, but need counsel review before we ship an image |
| WebRTC (Pipewire/GStreamer, LiveKit, or similar) | Mostly Apache/MIT/LGPL | Yes | Better than VNC for smooth watching; second step |
| Firecracker / Cloud Hypervisor on KVM | Apache-2.0 | Yes, needs bare metal or nested virt | Right isolation for multi-tenant (containers share a kernel); much more ops. `docs/vm-testing.md` already uses KVM for tests |
| Cloud Windows | Windows client multi-tenant hosting is limited to qualifying Enterprise-tier subscriptions on Azure/partners ([Microsoft](https://learn.microsoft.com/en-us/azure/virtual-machines/windows/windows-desktop-multitenant-hosting-deployment)) | n/a | Not a startup-friendly path. Defer; relay (b) covers Windows users |
| Cloud macOS | EULA: Apple hardware only, max two macOS VM instances per machine ([Apple forum](https://developer.apple.com/forums/thread/845455)) | n/a | Real Mac minis only, per-tenant hardware. Defer; relay (b) covers Mac users |

## 3. Accounts, billing, keys, safety
- Tokens: start with metered credits through our gateway (the mainstream user has no key); allow BYOK for power users.
  Stripe usage billing is the usual shape; credit packs avoid surprise bills. Show a per-task cost cap that the
  daemon enforces like the step cap (ADR-0006 item 4).
- Key custody: our provider keys live in a secrets manager, only on the gateway, never inside the sandbox (a prompt
  injection in a VM can read any env var). The sandbox gets a short-lived, per-session, spend-capped token.
  User BYOK keys are encrypted at rest with a per-tenant key, write-only, same as `PUT /v1/settings`.
- Never log: API keys, session tokens, screenshot bytes, typed text and action `text` fields, the task text beyond a hash,
  cookies. Log only ids, step counts, durations, risk class, halt reason, token counts.
- Privacy notice: extend the existing `privacy_notice` gate (`412 privacy_not_acknowledged`). Hosted text must say: screens
  leave your machine (b) or you act in our VM (a), which model provider sees them, retention period, and that nothing
  is used for training by us. ADR-0008 says no telemetry; hosted needs a separate, explicit, on-by-sign-up notice, and
  the local build stays telemetry-free.
- Safety remote: the gate and Stop must stay in the daemon next to the `Computer`, not in the browser. Confirmation is a
  pending answer on the session (works over any transport); no answer means no. Stop is the same `/stop` call, plus a
  server-side kill of the VM as a backstop. For (b) the connector halts on lost heartbeat.
- Abuse: one VM per session, egress allowlist or at least block of SMTP and internal ranges, hard wall-time and spend
  caps, per-account concurrency (one session, matching Q15), rate limits, signup friction (email plus payment).
  A hosted agent is a free browser for spam and scraping; plan for it from the first tester.
- Retention: default to deleting the VM and all frames at session end; keep the JSONL trace (no screenshots) for 30 days
  for support; user-visible delete. Keep-frames is opt-in, as locally (Q14).

## 4. H1: smallest hosted prototype (Linux only)
One container image: Xvfb + openbox + our `kilat` daemon with the X11 backend (SLICES V5) + noVNC. A thin control-plane
service (one small VM) with 5 hard-coded tester accounts: login, start session (spawn container, no pooling), proxy
`/v1` and SSE over TLS, show noVNC and the step list in a web page, Stop button, destroy on end. Model access via our
gateway key with a hard per-tester daily cap; no billing. Containers on one rented box are acceptable for trusted
testers only; real multi-tenant needs microVMs.

Rough cost for about 5 testers (estimates, not quotes):
- One 8-vCPU/16 GB Linux host for sessions, about $30-60 per month (Hetzner-class), or per-second sandboxes at about $0.05-0.20 per hour if we rent E2B instead.
- Control plane VM, about $5-10 per month. Domain and TLS, about $2 per month.
- Model tokens: about $0.1-1 per task. 5 testers x 10 tasks a week x $0.5 is about $100 per month. Cap it.
- Our time: the real cost. Roughly 2-3 weeks for slices H1.1 to H1.4.
No spend until the owner approves it (workspace rule).

## 5. Recommendation
1. Build shape (a) as H1, using the unchanged daemon in a container behind an authenticated proxy. It proves the
   ADR-0008 promise cheaply, and needs no connector.
2. Add the metered model gateway (c) next; it is useful on its own, even for local users.
3. Treat the relay (b) as a separate product later, only after (a) shows demand, because it has the largest privacy
   and Stop risk. Windows and macOS cloud desktops: do not build.
4. Keep Apache-2.0 core; hosted control plane can be a separate (closed or open) repo. Do not use AGPL parts (Daytona, OmniParser weights) in the service.

## Risks
- Prompt injection inside a VM that holds the user's logins; mitigate with fresh VM per session and no stored credentials in H1.
- Container isolation is not a tenant boundary; fine for 5 testers, not beyond.
- Token cost per task can exceed what mainstream users will pay; measure in H1 before choosing a price.
- Sites block datacenter IPs and captchas; a cloud desktop will fail on many real sites where a local one does not.
- Abuse and legal exposure (a hosted agent acts in our name and IP range).
- Vendor facts above come from search summaries; verify licences and prices at source before depending on them.
- Note: `docs/adr/` currently ends at 0008 (0009 is free); the brief said 0010, so the draft uses 0010 as asked.


---

## Proposed build slices


Each is demo-able alone. Nothing here starts until the owner answers the forks in plan.md and approves spend.

## H1.1: Desktop image
**Delivers:** a container with Xvfb, openbox, the Kilat X11 backend, `kilat daemon` and noVNC.
**Demo:** `podman run` the image, open the noVNC URL, run the calculator task from the CLI inside; watch it happen in the browser.
**Test:** `make testenv`-style script runs the calc task in the image with the fake provider and asserts `done`.

## H1.2: Authenticated remote /v1
**Delivers:** a small control plane that logs in 5 hard-coded users, starts one container per session, proxies `/v1` and SSE over TLS.
**Demo:** `curl` with a bearer token starts a session on the remote box and streams its events; a wrong token gets 401.
**Test:** integration test against a local control plane: start, events end in `halted`, confirm, stop (202), container gone within 5 s.

## H1.3: Watch and steer page
**Delivers:** one web page: task field, noVNC pane, step list, confirm dialog, always-visible Stop (reusing the V4 app UI where possible).
**Demo:** from a laptop with nothing installed, type a task, watch it run, answer a confirm, press Stop.
**Test:** Playwright against the container: a destructive-risk action shows the dialog; no answer within the timeout counts as denied; Stop ends the run in under 2 s.

## H1.4: Model gateway with caps
**Delivers:** an OpenAI-compatible gateway holding the provider key, issuing a per-session token with a spend and time cap; no key inside the sandbox.
**Demo:** tester starts a task with no key entered; it runs; a second task past the daily cap is refused with a clear message.
**Test:** unit test that the token is rejected after its cap; `env` and files in the container contain no provider key; logs contain no screenshot bytes or typed text.

## H1.5 (optional): Metering and retention
**Delivers:** per-user token and VM-time counters, session-end deletion of VM and frames, 30-day trace expiry, privacy notice on first login.
**Demo:** end a session, show the container and frames are gone and the usage page shows the cost.
**Test:** after session end no frame files exist; a trace older than 30 days is purged by the job.
