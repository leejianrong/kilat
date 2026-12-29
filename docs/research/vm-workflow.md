# KIL-22: a VM with Kilat inside, for people who will not run the agent on their own machine

Planning only. Nothing was built, downloaded or run. "(unverified)" marks facts I did not confirm from a source.

## What we already have
`testenv/vm.sh` does the hard part on an Ubuntu host: QEMU/KVM, Ubuntu 24.04 cloud image plus cloud-init to install GNOME,
autologin, one-time portal consent by QMP hardware clicks (the restore token then lives in the guest), an internal
snapshot `ready` (RAM and disk) restored in about 2 s, SSH on 127.0.0.1:2222, QMP for screenshots and power. It is a
dev tool: it needs `make build`, copies a debug binary in, uses a throwaway key and has no API forwarding. The product
version is the same machine with a polished host-side front end, `kilat vm ...`.

## Findings (with links)
- **Multipass** has no desktop in its images; Canonical's own how-to adds `ubuntu-desktop` plus xrdp and says it needs more
  resources. Its GUI is a manager, not a desktop. Drivers: QEMU on Linux and macOS, HCS on Windows (Hyper-V and VirtualBox
  deprecated from 1.17); snapshots exist for QEMU and Hyper-V. Too thin for a desktop agent.
  [set up a graphical interface](https://documentation.ubuntu.com/multipass/latest/how-to-guides/customise-multipass/set-up-a-graphical-interface/),
  [drivers](https://documentation.ubuntu.com/multipass/stable/explanation/driver)
- **Lima** uses Apple Virtualization.framework (`vz`) by default on macOS since v1.0; no Intel-on-ARM guests; macOS guests
  experimental since v2.1. [vz](https://lima-vm.io/docs/config/vmtype/vz/)
- **Quickemu** (MIT per SourceForge) is two commands, `quickget` then `quickemu`, from an ISO. It gives a VM but no
  snapshots-per-task, no API forwarding, no consent step. [repo](https://github.com/quickemu-project/quickemu)
- **QEMU WHPX** gives hardware acceleration on Windows hosts, x86_64 and arm64. Sources conflict on Windows Home
  (unverified; test on a Home machine). Hyper-V proper is Pro, Education, Enterprise only.
  [QEMU WHPX](https://www.qemu.org/docs/master/system/whpx.html)
- **VirtualBox**: base is GPLv3; the Extension Pack is proprietary, free only for personal or evaluation use.
  [PUEL](https://mirrors.sjtug.sjtu.edu.cn/gentoo/licenses/PUEL-12)
- **macOS guests**: licence allows two extra VM instances per Apple-branded Mac you own; the framework enforces a cap of two
  running. Apple hardware only. A third-party forum thread cites the licence wording, I did not read the EULA itself.
  [Apple forum](https://developer.apple.com/forums/thread/845455), [Eclectic Light](https://eclecticlight.co/2022/08/04/virtualisation-on-apple-silicon-macs-8-how-apple-limits-vms/)
- **Windows guests**: each VM needs its own licence; Microsoft's free dev VMs are Enterprise Evaluation, 90 days, cannot be
  activated. We cannot ship a Windows image. [dev VMs](https://developer.microsoft.com/downloads/virtual-machines),
  [licensing](https://microsoft.com/licensing/guidance/Windows-11-Licensing-for-Virtual-Desktops)
- **Clipboard**: QEMU has a built-in spice-agent clipboard (`qemu-vdagent`, QEMU 6.1+) but reports say it is unreliable on
  Wayland guests and works on X11. [kraxel](https://www.kraxel.org/blog/2021/05/qemu-cut-paste/),
  [Debian list](https://lists.debian.org/debian-user/2025/01/msg00630.html)
- **Secrets at boot**: systemd credentials can come from QEMU fw_cfg. [systemd](https://systemd.io/CREDENTIALS/).
  Not usable after a snapshot resume (no boot happens), which is our daily path.
- Not checked: UTM licence and scripting (`utmctl`), Vagrant licence (I recall BSL since 2023), Ubuntu image
  redistribution and trademark rules, GitHub release asset size limit (I recall 2 GiB).

## Storyboard (Ubuntu host)
First run, once:
```
$ kilat vm setup
Checking: KVM ok, qemu ok, 14 GB free, 6 GB RAM spare.            (or: "Add yourself to group kvm: sudo adduser $USER kvm, then log in again")
Downloading Ubuntu 24.04 (580 MB) ........ done
Building the desktop (about 15 min, once) ........ done
Installing Kilat in the VM ... Screen sharing: allowed. Saved clean state.
Which model? [1] OpenAI-compatible URL  [2] Ollama on this machine  > 1
URL: https://api.example.com/v1   Model: gpt-x
API key (hidden): ********     Stored in your keyring. It is never copied into the VM.
Ready. Try: kilat vm run "open the calculator and compute 17 times 23"
```
Daily:
```
$ kilat vm run "..."     # resumes the clean snapshot in ~2 s, starts the task, streams steps, prints the result
$ kilat vm watch         # live window of the guest screen (screenshots over QMP, ~2 fps), read-only
$ kilat vm stop          # asks the agent to stop; if the guest does not answer in 3 s, powers the VM off
$ kilat vm show          # interactive window: log in to a site by hand; kilat vm save work keeps that state
```
The desktop app gets one toggle, "Run in a VM", and its Stop button calls the same stop. Everything else is the normal
`kilat run`, `status`, `report` against a forwarded socket.

## How each requirement is met
- **Consent pre-granted.** Two ways. (1) Default: run the guest session on Xorg; the X11 backend has no consent dialog
  (ADR-0003 refinement) and `vm.sh xorg` already works. (2) Wayland guest: do the portal approval during setup (what
  `vm.sh snapshot` does with QMP clicks) and keep the restore token in the saved state. The VM is the user's explicit
  consent boundary, so setup states that screen sharing is allowed inside it. Recommend (1), keep (2) for testing Wayland.
- **Model key never in the guest.** The host runs a small per-VM relay on 127.0.0.1 (random port, random bearer token,
  alive only while the VM runs). The guest daemon is set to `base_url=http://10.0.2.2:PORT/v1` (already how vm.sh reaches a
  host model) with the throwaway token; the relay adds the real key and forwards to the real endpoint. The real key is read
  from the host keyring, held in relay memory, never in argv, a file, cloud-init seed, snapshot or log. A prompt-injected
  agent in the guest can then leak at most a token that dies at `stop`. Cost: one more host process, and the relay sees
  prompts and screenshots (it must not log bodies).
- **Watch and stop.** Guest daemon keeps its Unix socket (ADR-0002 holds: no network port in the guest or on the host
  listener side). Host forwards it over SSH (`ssh -L host.sock:guest.sock`, throwaway ed25519 key, 127.0.0.1 only) to
  `$XDG_RUNTIME_DIR/kilat-vm.sock`, so events, steps and `stop` are the existing API. Hard stop does not use the guest:
  QMP `quit` (power off) then discard the run state. Live screen uses QMP `screendump`, also independent of the guest.
- **Files and clipboard.** Default none. `kilat vm put FILE` / `get PATH` copy explicitly over scp to `~/Shared` in the
  guest. `kilat vm paste` / `copy` move one text blob via SSH and `xclip`. No shared folder (virtiofs or 9p): a mounted
  host directory is readable by a hijacked agent. No continuous clipboard sync: it hands the host's passwords to the guest
  and is flaky on Wayland. Privacy cost of the explicit commands: only what you name leaves or enters.
- **Accounts.** Guest has none of yours. Use throwaway or scoped accounts, typed by you in `vm show`. If you want a logged-in
  start, `vm save NAME` stores a snapshot; it contains cookies and sessions, so keep it in a 0700 directory, label it
  secret, and offer `vm forget NAME`. Mention that a saved logged-in state is a credential.
- **Snapshots.** Layers: base disk (read-only) -> `ready` (desktop up, consent, Kilat daemon running) -> per-task run.
  Every `vm run` resumes `ready`; stop discards the run. Named snapshots are opt-in. The RAM part of a snapshot ties to
  the QEMU version and device set: after a QEMU upgrade, `vm setup --repair` rebuilds `ready` (about 1 min from the disk).
- **Costs.** Measured on the dev VM: 580 MB download, about 7 GB disk after install, up to 8 GB with the snapshot, 6 GB RAM
  and 4 CPUs while running (could be trimmed, unverified). Idle host cost when stopped: disk only.

## Hypervisor and image delivery per host
| Host | Hypervisor | Image | Notes |
|------|-----------|-------|-------|
| Ubuntu / Linux | QEMU/KVM, driven directly by `kilat vm` | build from Ubuntu cloud image (as vm.sh); later a prebuilt qcow2 | `apt install qemu-system-x86 qemu-utils`; GPL tool run as a separate process, not linked |
| macOS (Apple silicon) | QEMU with HVF, arm64 Ubuntu guest; Virtualization.framework (via Lima or own code) as the alternative | same recipe, arm64 cloud image | QEMU keeps one code path and has QMP; VZ is faster to boot but has no QMP, so Stop and screenshots need other code. Needs an arm64 Kilat build |
| macOS (Intel) | QEMU HVF, x86_64 guest | as Linux | low priority |
| Windows Pro/Ent | QEMU with WHPX (same code); Hyper-V as the alternative | as Linux | Home: WHPX unverified; Hyper-V not available |
| Anywhere | VirtualBox | n/a | GPL base is fine, Extension Pack is not needed for us; slower to script, second code path. Not chosen |
| Anywhere | Multipass, Quickemu, UTM, Vagrant | n/a | no snapshot-per-task desktop, no QMP or consent handling; each would sit on top of QEMU/VZ anyway |

macOS and Windows as guests: out for now. macOS guest means Apple hardware, two VMs at most, and Kilat's macOS backend does
not exist yet. Windows guest means the user brings a licence (or a 90-day evaluation) and the Windows backend does not exist.
Both come after their backends.

## Image delivery choice
A: build locally from the Ubuntu cloud image with cloud-init (today's way): no redistribution question, but 15 minutes
and a 580 MB download. B: ship a prebuilt qcow2: first run in minutes, but we host a few GB, must check Ubuntu trademark and
redistribution rules (unverified), and keep it patched. Start with A and a clear progress display; add B once the flow is proven.

## Recommendation
Build `kilat vm` as a Rust host-side front end over QEMU, with vm.sh as the reference. Ubuntu host first, Xorg guest
by default, host-side key relay, SSH-forwarded socket, QMP power-off as the real Stop, per-task snapshot revert, explicit
file and text transfer only. macOS and Windows hosts reuse the same code on HVF and WHPX. Write ADR-0011.

## Risks
- 15-minute first run feels broken without good progress and resume; a partial cloud-init failure needs a clear retry.
- `/dev/kvm` access and missing QEMU are the likeliest first errors; `kilat vm doctor` must name the fix in one line.
- Xorg guest hides Wayland-only bugs; the Wayland guest stays in CI-less manual checks (no KVM on GitHub runners).
- Shipping QEMU binaries ourselves triggers GPL source obligations; depend on the system package instead.
- The relay is a new local listener; bind loopback only, random token, no body logging.
- Snapshot incompatibility across QEMU upgrades; guest kernel and GNOME updates inside the guest (disable unattended upgrades or rebuild).
- Guest escape is a hypervisor bug class, not ours; say plainly that a VM lowers risk, it does not remove it, and the model
  provider still sees the guest screen.


---

## Proposed build slices


Each slice ends in something you can demonstrate. VM1 is the riskiest and comes first.

## VM1: `kilat vm setup` and `kilat vm run` on an Ubuntu host

**Delivers:** the vm.sh flow as a host command with no repo checkout, Xorg guest, Kilat installed in it.

1. Port provisioning, up, snapshot and down from `testenv/vm.sh` into `kilat vm` (state in the XDG data dir).
2. Guest on Xorg; install the matching release binary in the guest; `kilat vm doctor` for KVM, qemu, disk, RAM.
3. `kilat vm run "task"` resumes `ready`, runs the task, prints the result.

**Demo:** on a clean Ubuntu box, `kilat vm setup`, then `kilat vm run "open the calculator and compute 17 times 23"`.
**Test plan:** `doctor` unit tests on fake probes (no KVM, no qemu, low disk give one-line fixes); a manual clean-box setup
timed; resume-to-ready under 10 s on the dev VM.

## VM2: host drives the guest: forwarded socket, key relay, hard Stop

1. SSH-forward the guest socket to a host socket; `kilat status/run/report` work against it.
2. Per-VM loopback relay that adds the keyring key; the guest gets a throwaway token.
3. `kilat vm stop`: API stop, then QMP power-off after 3 s. `kilat vm watch` shows QMP screenshots.

**Demo:** run a task, wedge the guest (`kill -STOP` the daemon over SSH), press Stop, the VM is gone in under 5 s.
**Test plan:** a relay test with a fake upstream proves the guest request carries the real key only on the host leg;
grep of guest disk, seed and snapshot for the key finds nothing; stop test against a frozen guest in the KVM VM.

## VM3: clean state per task, saved states, transfer

1. Every `run` resumes `ready` and discards the run; `save NAME` / `forget NAME` / `run --from NAME`.
2. `put`, `get`, `paste`, `copy` over SSH; `vm show` opens an interactive window.

**Demo:** create a file in the guest, `stop`, `run` again: it is gone. `put` a file, the agent opens it, `get` the result.
**Test plan:** KVM test checks a marker file does not survive a run, and a saved state does; scp round trip hash match;
named-snapshot directory is mode 0700.

## VM4: app toggle and prebuilt image

1. "Run in a VM" toggle and setup progress screen in the Tauri app; Stop calls the VM stop.
2. Publish a prebuilt qcow2 with the release (after the redistribution check), `setup` prefers it and verifies a checksum.

**Demo:** a non-developer installs the app, clicks the toggle, finishes setup in minutes and sends a task.
**Test plan:** download interrupted and resumed; bad checksum is refused with a plain message; fallback to the local build.

## VM5: macOS and Windows hosts (spike, then build)

1. macOS Apple silicon: QEMU with HVF and an arm64 Ubuntu guest, same `kilat vm`. Decide against Virtualization.framework.
2. Windows: QEMU with WHPX; test on Home and Pro, record which work.

**Demo:** the VM1 demo on a Mac and on a Windows Pro machine.
**Test plan:** the host-agnostic parts (relay, forward, stop) run in CI against a fake QEMU; real boot is a manual checklist per OS.
