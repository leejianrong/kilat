#!/bin/bash
# Installs kilat for the current user: ~/.local/bin/kilat. No sudo. Checks what the binary needs at run time.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
dest=${KILAT_PREFIX:-$HOME/.local}/bin
mkdir -p "$dest"
install -m 755 "$here/kilat" "$dest/kilat"
echo "installed $dest/kilat"
case ":$PATH:" in *":$dest:"*) ;; *) echo "add $dest to your PATH" ;; esac
missing=$(ldd "$dest/kilat" | awk '/not found/ {print $1}')
if [ -n "$missing" ]; then
  echo "missing libraries: $missing"
  echo "on Ubuntu: sudo apt install libpipewire-0.3-0t64   (kilat links PipeWire, which Wayland sessions use; a source build with --no-default-features does not need it)"
  exit 1
fi
"$dest/kilat" --version
