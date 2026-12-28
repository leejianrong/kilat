#!/bin/bash
# Guest side of the app eval suite: close every app, reset state, open the one the task needs.
# Usage: vm_setup.sh calc|files|settings|firefox
. /tmp/env.sh
pkill -f '^gnome-calculator$'; pkill -x nautilus; pkill -x gnome-control-c
pkill -f '^/snap/firefox/'; pkill -f 'http.server 8123'
mkdir -p ~/Documents; rm -rf ~/Documents/reports
gsettings set org.gnome.desktop.interface color-scheme default
: >/tmp/http.log
open() { setsid -f "$@" >>"${LOG:-/dev/null}" 2>&1 </dev/null; }
case "$1" in
calc) open gnome-calculator ;;
files) open nautilus "$HOME" ;;
settings) open gnome-control-center ;;
firefox) cd /tmp; LOG=/tmp/http.log open python3 -m http.server 8123 --bind 127.0.0.1; open firefox ;;
*) echo "usage: $0 calc|files|settings|firefox" >&2; exit 2 ;;
esac
sleep "${2:-4}"
