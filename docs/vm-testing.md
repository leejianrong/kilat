# Testing in the KVM desktop VM

Use the VM when a check needs a real desktop: real apps (Firefox is a snap, which wants a full systemd), a normal
login session, or another desktop such as X11. For capture, typing, the safety gate and stop, the podman container
(`make testenv-*`) is faster and is the default. Nothing here moves the pointer or types on your own desktop: the guest
has no display of its own and is reached only over SSH on 127.0.0.1:2222 and QEMU's monitor socket.

## Prerequisites

- `/dev/kvm` readable and writable by you (group `kvm`), and `qemu-system-x86_64`, `qemu-img`, `xorriso`, `python3`.
- About 8 GB of disk (580 MB base image, a sparse 30 GB overlay that grows to about 7 GB, plus the snapshot), 6 GB of
  RAM and 4 CPUs while it runs. Keep to one heavy job at a time.
- A built kilat: `make build`. The binary is copied into the guest, so build on the host, never in the guest.

## First time (about 15 minutes)

```bash
make vm-up          # downloads the Ubuntu 24.04 cloud image, installs the desktop with cloud-init, reboots into GNOME
make vm-snapshot    # approves the screen-sharing dialog once, switches off the lock screen, saves RAM and disk
```

State lives in `~/.local/share/kilat-vm` (override with `KILAT_VM_DIR`). It holds the base image, a throwaway SSH key,
the cloud-init seed, the overlay disk and the snapshot. Nothing in it is a secret that matters; delete it any time.

## Every day (seconds)

```bash
make vm-up          # restores the snapshot in about 2 seconds: logged in, consent already granted
make vm-eval        # the four app tasks: fake-model baseline must be 0/4, then each task's solve must pass (4/4)
make vm-down        # stops it; the next vm-up starts from the snapshot again
```

Each `up` reverts the disk and memory to the snapshot, so a run never inherits state from the last one: files you copied
into the guest, apps you opened and anything you changed are gone. The scripts copy what they need in every time.

Handy: `testenv/vm.sh ssh [cmd]` (run in the guest; start with `. /tmp/env.sh` for the session environment),
`vm.sh shot FILE.png` (screenshot of the guest screen), `vm.sh click X Y` (hardware click from outside the guest).
`vm.sh up cold` boots from the disk and ignores the snapshot; `vm.sh reset` deletes everything but the base image.

## Scoring a model, or recording a run

`make vm-eval` proves the checks can fail and pass; it does not score a model. To score one, point `kilat eval` at it:

```bash
testenv/vm.sh ssh '. /tmp/env.sh; KILAT_BASE_URL=... KILAT_MODEL=... /tmp/kilat eval /tmp/suite-apps.json'
```

(`make vm-eval` leaves `/tmp/kilat` and `/tmp/suite-apps.json` in the guest until the next `down`.) A hosted model
is reached over the guest's NAT. A model on the host is at `http://10.0.2.2:PORT/v1`.

To record a run with [semula](https://github.com/leejianrong/semula) as the model (0.9.0 or later, which can show
screenshots to the answerer): start `SEMULA_MODE=record SEMULA_PORT=8081 semula serve` on the host, run
`kilat run --no-tools "<task>"` in the guest with `KILAT_BASE_URL=http://10.0.2.2:8081/v1 KILAT_MODEL=semula`, then
answer each parked call: `semula pending`, `semula show ID --save-images DIR` (look at the PNG or JPEG), `semula
answer ID --text '{"intent":"...","risk":"none","action":"click","x":1,"y":2}'`. Calls for a low-risk action or Enter
are followed by a safety-check call that wants `{"verdict":"allow"}`. Each answer must arrive within the provider's
60-second timeout. Export with `semula export default --dir testenv/recordings/NAME`; replay steps are in
`testenv/README`. A worked example is `testenv/recordings/calculator`.

## How it works

- `testenv/vm.sh` builds the guest (cloud-init user `kilat`, GNOME autologin, Wayland) and runs QEMU headless with KVM,
  a virtio GPU, a USB tablet and keyboard. A QEMU internal snapshot named `ready` holds RAM and disk.
- The consent dialog for screen sharing and remote control is approved once with hardware clicks sent through QMP.
  The portal then saves a restore token in the guest, and later runs show no dialog.
- Checks read real state: AT-SPI (`testenv/atspi.py`), files, gsettings and a local HTTP log. See `testenv/README`.

## Gotchas we hit

- Never kill `gnome-initial-setup`: it ends the session. The Welcome dialog is switched off in cloud-init instead.
- The guest has no password, so a locked screen cannot be opened and blocks input and capture. `vm.sh snapshot` turns
  off idle and lock; if you take a snapshot some other way, do the same first.
- A background process started over SSH must redirect all three streams (`setsid -f cmd >/dev/null 2>&1 </dev/null`)
  or the SSH session never returns.
- `pkill -x` takes at most 15 characters of the process name: use `-f` with an anchored pattern for longer names.
- Changing the QEMU devices or memory in `vm.sh` invalidates the snapshot: run `vm.sh up cold`, then `vm.sh snapshot`.
- No KVM on GitHub's runners, so none of this runs in CI. The container checks are the CI path.
