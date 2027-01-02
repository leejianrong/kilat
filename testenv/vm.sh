#!/bin/bash
# Full Ubuntu 24.04 desktop (GNOME Wayland) in a KVM guest, for tests that need a real session, real apps, or another
# desktop. Never touches the host desktop. Usage: vm.sh up [cold]|snapshot|down|run CMD|sh CMD|xorg|stage|ssh [cmd...]|shot FILE.png|click X Y|reset
# State lives in $KILAT_VM_DIR (default ~/.local/share/kilat-vm); the guest listens on 127.0.0.1:2222 only.
set -euo pipefail
D=${KILAT_VM_DIR:-$HOME/.local/share/kilat-vm}
SNAP=ready
ROOT=$(cd "$(dirname "$0")/.." && pwd)
IMG_URL=https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-amd64.img
SSH=(ssh -i "$D/id_ed25519" -p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=3 kilat@127.0.0.1)
running() { [ -f "$D/qemu.pid" ] && kill -0 "$(cat "$D/qemu.pid")" 2>/dev/null; }

provision() { # first run only: base image, throwaway ssh key, cloud-init seed, overlay disk
  mkdir -p "$D/seed"
  [ -f "$D/noble.img" ] || curl -fL -o "$D/noble.img" "$IMG_URL"
  [ -f "$D/id_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C kilat-vm -f "$D/id_ed25519"
  cat >"$D/seed/user-data" <<EOT
#cloud-config
hostname: kilat-vm
users:
  - name: kilat
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    lock_passwd: true
    ssh_authorized_keys: [$(cat "$D/id_ed25519.pub")]
package_update: true
packages: [ubuntu-desktop-minimal, gnome-calculator, gnome-text-editor, python3-gi, gir1.2-gtk-3.0]
write_files:
  - path: /etc/gdm3/custom.conf
    content: |
      [daemon]
      AutomaticLoginEnable=true
      AutomaticLogin=kilat
      WaylandEnable=true
runcmd:
  - systemctl set-default graphical.target
  - [sudo, -u, kilat, sh, -c, 'mkdir -p ~/.config && echo yes > ~/.config/gnome-initial-setup-done']  # no Welcome dialog
  - touch /var/lib/kilat-provisioned
power_state: {mode: reboot, condition: true}
EOT
  printf 'instance-id: kilat-vm-1\nlocal-hostname: kilat-vm\n' >"$D/seed/meta-data"
  xorriso -as mkisofs -quiet -o "$D/seed.iso" -V cidata -J -r "$D/seed/user-data" "$D/seed/meta-data" 2>/dev/null
  qemu-img create -q -f qcow2 -F qcow2 -b "$D/noble.img" "$D/disk.qcow2" 30G
}

stage() { # copy the host's kilat build and the helper scripts into the guest, and write the session environment
  [ -x "$ROOT/target/debug/kilat" ] || { echo "build kilat first (make build)" >&2; return 1; }
  scp -qr -i "$D/id_ed25519" -P 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
    "$ROOT/target/debug/kilat" "$ROOT"/testenv/{vm_setup.sh,atspi.py,atspi_extents.py,press.py,suite-apps.json,suite-hard.json,check_office.py,check_tasks.py,mail_seed.py,oracle_mail.py,pages_server.py,pages} "$ROOT"/bench/xframes.sh kilat@127.0.0.1:/tmp/
  # text mode reads the screen with OCR and a detector: give the guest the models the host already has (no download there)
  local models=${KILAT_MODELS_DIR:-$HOME/.local/share/kilat/models}
  if [ -d "$models" ]; then
    "${SSH[@]}" 'mkdir -p /tmp/models'
    scp -qr -i "$D/id_ed25519" -P 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR "$models"/. kilat@127.0.0.1:/tmp/models/
  fi
  "${SSH[@]}" 'chmod +x /tmp/kilat /tmp/*.sh /tmp/*.py; cat > /tmp/env.sh' <<'EOT'
export KILAT_MODELS_DIR=/tmp/models
export XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus WAYLAND_DISPLAY=wayland-0 XDG_STATE_HOME=/tmp/state XDG_CURRENT_DESKTOP=ubuntu:GNOME # Settings refuses to start without it
if grep -q '^WaylandEnable=false' /etc/gdm3/custom.conf; then unset WAYLAND_DISPLAY; export DISPLAY=:0 XDG_SESSION_TYPE=x11 XAUTHORITY=/run/user/1000/gdm/Xauthority; fi
EOT
}

qmp() { python3 - "$D/qmp.sock" "$@" <<'EOT'
import socket, json, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); f = s.makefile("rw"); f.readline()
def q(c, **a):
    f.write(json.dumps({"execute": c, "arguments": a}) + "\n"); f.flush()
    while True:
        r = json.loads(f.readline())
        if "return" in r or "error" in r: return r
q("qmp_capabilities")
print(q(sys.argv[2], **json.loads(sys.argv[3] if len(sys.argv) > 3 else "{}")))
EOT
}

case "${1:-}" in
up) # `up cold` ignores the snapshot and boots from the disk
  running && { echo "already running"; exit 0; }
  [ -f "$D/disk.qcow2" ] || provision
  rm -f "$D/qmp.sock"
  view=(-display none); [ -n "${VNC:-}" ] && view=(-display none -vnc 127.0.0.1:1) # VNC=1: watch on localhost:5901
  load=()
  if [ "${2:-}" != cold ] && qemu-img snapshot -l "$D/disk.qcow2" 2>/dev/null | grep -qw "$SNAP"; then load=(-loadvm "$SNAP"); fi
  qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 6G \
    -drive file="$D/disk.qcow2",if=virtio -drive file="$D/seed.iso",if=virtio,format=raw,readonly=on \
    -nic user,hostfwd=tcp:127.0.0.1:2222-:22 -device virtio-vga -device qemu-xhci -device usb-tablet -device usb-kbd \
    "${view[@]}" \
    -qmp unix:"$D/qmp.sock",server,nowait -pidfile "$D/qemu.pid" -daemonize "${load[@]}"
  for _ in $(seq 1 120); do # a cold first boot installs the desktop and reboots: allow ~20 min
    "${SSH[@]}" 'test -f /var/lib/kilat-provisioned && systemctl is-active -q gdm && loginctl list-sessions --no-legend | grep -q seat0' 2>/dev/null && break
    sleep 10
  done || true
  "${SSH[@]}" "sudo date -s @$(date +%s) >/dev/null" 2>/dev/null || { echo "vm did not become ready" >&2; exit 1; } # a restored guest wakes with the clock of the snapshot
  echo "vm ready${load:+ (restored snapshot $SNAP)}: $0 ssh | $0 shot FILE" ;;
snapshot) # save the running, logged-in guest (RAM and disk) so `up` resumes in seconds with the same clean state.
  # The lock screen is switched off first: the guest has no password, and a locked session blocks input and capture.
  running || { echo "run 'up' first" >&2; exit 1; }
  stage
  "${SSH[@]}" '. /tmp/env.sh; gsettings set org.gnome.desktop.interface toolkit-accessibility true; gsettings set org.gnome.desktop.session idle-delay 0; gsettings set org.gnome.desktop.screensaver lock-enabled false; gsettings set org.gnome.desktop.screensaver idle-activation-enabled false; test -f ~/.config/kilat/portal-token' || approve=1
  if [ -n "${approve:-}" ]; then # one-time screen-sharing consent, saved as a token in the snapshot
    "${SSH[@]}" '. /tmp/env.sh; (setsid -f /tmp/kilat probe --out /tmp/c0.jpg >/tmp/probe.log 2>&1 </dev/null); sleep 6'
    "$0" click 923 323; sleep 1; "$0" click 960 189; sleep 4
    "${SSH[@]}" 'test -f ~/.config/kilat/portal-token' || { echo "portal approval failed (see $0 shot)" >&2; exit 1; }
  fi
  "${SSH[@]}" 'sync; pkill -x gnome-calculator; pkill -x nautilus; pkill -x gnome-control-c; pkill -f "^/snap/firefox/"; true' 2>/dev/null
  qmp human-monitor-command "{\"command-line\":\"delvm $SNAP\"}" >/dev/null
  qmp human-monitor-command "{\"command-line\":\"savevm $SNAP\"}" | grep -q "'return': ''" && { touch "$D/has-snapshot"; echo "snapshot '$SNAP' saved"; } ;;
down) # with a snapshot the next `up` reverts to it anyway, so just stop; without one, power off cleanly
  running || { echo "not running"; exit 0; }
  if [ ! -f "$D/has-snapshot" ]; then
    "${SSH[@]}" 'sudo poweroff' 2>/dev/null || true
    for _ in $(seq 1 30); do running || exit 0; sleep 1; done
  fi
  qmp quit >/dev/null ;;
xorg) # switch the guest to the "Ubuntu on Xorg" session (GDM auto-login restarts); `up` reverts to the Wayland snapshot
  "${SSH[@]}" 'sudo sed -i "s/^WaylandEnable=.*/WaylandEnable=false/" /etc/gdm3/custom.conf && sudo systemctl restart gdm' 2>/dev/null || true
  for _ in $(seq 1 30); do
    "${SSH[@]}" 'pgrep -x Xorg >/dev/null && test -S /tmp/.X11-unix/X0' 2>/dev/null && { stage; echo "guest is on Xorg: $0 sh CMD"; exit 0; }
    sleep 3
  done
  echo "guest did not reach an Xorg session" >&2; exit 1 ;;
stage) stage ;;
run) shift; stage && exec "${SSH[@]}" ". /tmp/env.sh; $*" ;; # stage, then run a shell command in the guest session
sh) shift; exec "${SSH[@]}" ". /tmp/env.sh; $*" ;; # the same without re-staging
ssh) shift; exec "${SSH[@]}" "$@" ;;
shot) # QMP screendump; the host never sees the guest through its own display
  qmp screendump "{\"filename\":\"$(realpath -m "${2:?usage: vm.sh shot FILE.png}")\",\"format\":\"png\"}" >/dev/null ;;
click) # left click at guest pixel X Y, sent as hardware input from outside the guest (works before any portal consent)
  qmp input-send-event "{\"events\":[{\"type\":\"abs\",\"data\":{\"axis\":\"x\",\"value\":$((${2:?X} * 32767 / 1279))}},{\"type\":\"abs\",\"data\":{\"axis\":\"y\",\"value\":$((${3:?Y} * 32767 / 799))}}]}" >/dev/null
  sleep 0.3
  for down in true false; do
    qmp input-send-event "{\"events\":[{\"type\":\"btn\",\"data\":{\"button\":\"left\",\"down\":$down}}]}" >/dev/null; sleep 0.15
  done ;;
reset) running && { echo "run 'down' first" >&2; exit 1; }; rm -rf "$D/disk.qcow2" "$D/seed.iso" "$D/seed" "$D/has-snapshot" ;;
*) echo "usage: $0 up [cold]|snapshot|down|run CMD|sh CMD|xorg|stage|ssh [cmd...]|shot FILE.png|click X Y|reset" >&2; exit 2 ;;
esac
