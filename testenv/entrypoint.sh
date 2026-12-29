#!/bin/bash
# Headless GNOME session for testing kilat. Spike: logs go to /tmp/*.log.
set -u
export XDG_RUNTIME_DIR=/tmp/xdg-runtime
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_DESKTOP=gnome
# Private stand-in for the system bus so gnome-shell's login manager proxy can connect.
SYSBUS=$(dbus-daemon --session --fork --print-address --address=unix:path=/tmp/fake-system-bus)
export DBUS_SYSTEM_BUS_ADDRESS=$SYSBUS
exec dbus-run-session -- bash -c '
  printf "export XDG_RUNTIME_DIR=%s DBUS_SESSION_BUS_ADDRESS=%s DBUS_SYSTEM_BUS_ADDRESS=%s WAYLAND_DISPLAY=wayland-0 DISPLAY=:0 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME\n" "$XDG_RUNTIME_DIR" "$DBUS_SESSION_BUS_ADDRESS" "$DBUS_SYSTEM_BUS_ADDRESS" > /tmp/session.env
  # An unlocked login keyring (empty password) so the Secret Service answers without a prompt.
  echo | gnome-keyring-daemon --unlock --components=secrets >/tmp/keyring.log 2>&1
  pipewire >/tmp/pipewire.log 2>&1 &
  wireplumber >/tmp/wireplumber.log 2>&1 &
  sleep 1
  gnome-shell --headless --wayland --virtual-monitor 1280x800 >/tmp/gnome-shell.log 2>&1 &
  sleep 6
  export WAYLAND_DISPLAY=wayland-0 DISPLAY=:0
  /usr/libexec/xdg-desktop-portal-gnome >/tmp/portal-gnome.log 2>&1 &
  /usr/libexec/xdg-desktop-portal >/tmp/portal.log 2>&1 &
  sleep 2
  echo "session up"; exec "$@"
' -- "$@"
