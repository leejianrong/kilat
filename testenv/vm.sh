#!/bin/bash
# Full Ubuntu 24.04 desktop (GNOME Wayland) in a KVM guest, for tests that need a real session, real apps, or another
# desktop. Never touches the host desktop. Usage: vm.sh up|down|ssh [cmd...]|shot FILE.png|click X Y|reset
# State lives in $KILAT_VM_DIR (default ~/.local/share/kilat-vm); the guest listens on 127.0.0.1:2222 only.
set -euo pipefail
D=${KILAT_VM_DIR:-$HOME/.local/share/kilat-vm}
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
up)
  running && { echo "already running"; exit 0; }
  [ -f "$D/disk.qcow2" ] || provision
  rm -f "$D/qmp.sock"
  qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 6G \
    -drive file="$D/disk.qcow2",if=virtio -drive file="$D/seed.iso",if=virtio,format=raw,readonly=on \
    -nic user,hostfwd=tcp:127.0.0.1:2222-:22 -device virtio-vga -device qemu-xhci -device usb-tablet -device usb-kbd -display none \
    -qmp unix:"$D/qmp.sock",server,nowait -pidfile "$D/qemu.pid" -daemonize
  for _ in $(seq 1 120); do # the first boot installs the desktop and reboots: allow ~20 min
    "${SSH[@]}" 'test -f /var/lib/kilat-provisioned && systemctl is-active -q gdm && loginctl list-sessions --no-legend | grep -q seat0' 2>/dev/null && { echo "vm ready: $0 ssh | $0 shot FILE"; exit 0; }
    sleep 10
  done
  echo "vm did not become ready" >&2; exit 1 ;;
down)
  running || { echo "not running"; exit 0; }
  "${SSH[@]}" 'sudo poweroff' 2>/dev/null || true
  for _ in $(seq 1 30); do running || exit 0; sleep 1; done
  qmp quit >/dev/null ;;
ssh) shift; exec "${SSH[@]}" "$@" ;;
shot) # QMP screendump; the host never sees the guest through its own display
  qmp screendump "{\"filename\":\"$(realpath -m "${2:?usage: vm.sh shot FILE.png}")\",\"format\":\"png\"}" >/dev/null ;;
click) # left click at guest pixel X Y, sent as hardware input from outside the guest (works before any portal consent)
  qmp input-send-event "{\"events\":[{\"type\":\"abs\",\"data\":{\"axis\":\"x\",\"value\":$((${2:?X} * 32767 / 1279))}},{\"type\":\"abs\",\"data\":{\"axis\":\"y\",\"value\":$((${3:?Y} * 32767 / 799))}}]}" >/dev/null
  sleep 0.3
  for down in true false; do
    qmp input-send-event "{\"events\":[{\"type\":\"btn\",\"data\":{\"button\":\"left\",\"down\":$down}}]}" >/dev/null; sleep 0.15
  done ;;
reset) running && { echo "run 'down' first" >&2; exit 1; }; rm -rf "$D/disk.qcow2" "$D/seed.iso" "$D/seed" ;;
*) echo "usage: $0 up|down|ssh [cmd...]|shot FILE.png|click X Y|reset" >&2; exit 2 ;;
esac
