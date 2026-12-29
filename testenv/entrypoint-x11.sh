#!/bin/bash
# An X11 session for testing kilat: Xvfb with a window manager (openbox), no desktop shell, no portals.
set -u
export XDG_RUNTIME_DIR=/tmp/xdg-runtime
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export XDG_SESSION_TYPE=x11 DISPLAY=:0 GDK_BACKEND=x11
Xvfb :0 -screen 0 1280x800x24 >/tmp/xvfb.log 2>&1 &
sleep 1
exec dbus-run-session -- bash -c '
  printf "export XDG_RUNTIME_DIR=%s DBUS_SESSION_BUS_ADDRESS=%s DISPLAY=:0 XDG_SESSION_TYPE=x11 GDK_BACKEND=x11\n" "$XDG_RUNTIME_DIR" "$DBUS_SESSION_BUS_ADDRESS" > /tmp/session.env
  openbox >/tmp/openbox.log 2>&1 &
  sleep 1
  echo "session up"; exec "$@"
' -- "$@"
