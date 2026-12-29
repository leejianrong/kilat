# ADR-0011: A `kilat vm` front end runs the agent inside a QEMU guest, with the key kept on the host

- Status: Proposed
- Date: 2026-12-30
- Deciders: Jian

## Context

Some people will not run a computer-use agent on their own machine (ADR-0008 puts privacy first). Kilat can already live
inside a guest: `testenv/vm.sh` builds an Ubuntu 24.04 desktop under QEMU/KVM, approves screen sharing once, snapshots it
and resumes in about 2 seconds. It is a developer script. A normal user needs one setup command, a daily command, a Stop that
works when the guest is wedged, and a safe way for the model key and files to cross the boundary, without learning VMs.

## Decision

Add a `kilat vm` command group on the host (`setup`, `doctor`, `run`, `watch`, `show`, `stop`, `save`, `put`, `get`, `paste`,
`copy`, `reset`). It drives QEMU as a separate process (not linked) and keeps the existing daemon API unchanged.

- **Hypervisor:** QEMU everywhere: KVM on Linux, HVF on macOS, WHPX on Windows. One code path, QMP for screenshots and
  power. Linux ships first.
- **Image:** built locally from the Ubuntu 24.04 cloud image with cloud-init (as vm.sh does). A prebuilt image is a later
  option once redistribution terms are checked.
- **Consent:** the guest session runs on Xorg by default, which needs no portal dialog (ADR-0003 X11 backend). A Wayland
  guest does the portal approval at setup and keeps the restore token in the saved state.
- **Control path:** the guest daemon keeps its Unix socket (ADR-0002). The host forwards it over SSH (127.0.0.1, per-VM
  key) to a host socket, so the CLI and app use the same `/v1` API.
- **Stop:** ask the daemon to stop; if there is no answer in 3 seconds, power the VM off through QMP. The Stop button works
  with a wedged guest.
- **Key:** the real key stays in the host keyring. A per-VM loopback relay on the host adds it to model requests; the guest
  gets only a throwaway token and `base_url=http://10.0.2.2:PORT/v1`. The key is never in the guest, a seed disk, a
  snapshot, argv or logs, and the relay does not log bodies.
- **State:** base disk, a `ready` snapshot, and a discarded run state per task. Named snapshots are opt-in and treated as
  secrets because they can hold logged-in sessions.
- **Transfer:** no shared folder and no continuous clipboard. `put` and `get` copy named files; `paste` and `copy` move one
  text value, each on explicit command.
- **Guests:** Ubuntu only. macOS guests (Apple hardware, two VMs at most) and Windows guests (a licence per VM, 90-day
  evaluation images only) wait for those backends.

## Alternatives considered

| Option | Why not |
|--------|---------|
| Multipass | Images have no desktop; installing one by hand is the problem we are solving |
| Quickemu or UTM front end | Create a VM but give no per-task snapshots, consent handling, API forwarding or QMP Stop; still QEMU underneath |
| Lima or Virtualization.framework on macOS | Faster boot, but no QMP, so Stop and screenshots need separate code; keep as a later option |
| VirtualBox | Second code path, slower to script, Extension Pack is proprietary |
| Copy the key into the guest | A prompt-injected agent could read and leak it |
| Shared folder and synced clipboard | Expose host files and clipboard contents to the agent |
| Ship QEMU binaries ourselves | GPL source obligations; use the system package |

## Consequences

Users get a VM without VM knowledge, and the agent never touches the host desktop. We own a new host component set
(setup, relay, forward, power control) and a 15-minute first run, which needs good progress and retry. Snapshots depend on the
QEMU version and device set, so upgrades need a rebuild step. The relay sees prompts and screenshots on the host. A VM
lowers risk, it does not remove it, and the model provider still receives the guest screen. Open points to check: Ubuntu
image redistribution, WHPX on Windows Home, `/dev/kvm` permissions on a stock Ubuntu desktop.
