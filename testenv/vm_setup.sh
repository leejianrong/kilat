#!/bin/bash
# Guest side of the app eval suite: close every app, reset state, open the one the task needs.
# Usage: vm_setup.sh calc|files|settings|firefox|pages|office
. /tmp/env.sh
pkill -f '^gnome-calculator$'; pkill -x nautilus; pkill -x gnome-control-c
pkill -f '^/snap/firefox/'; pkill -f 'http.server 8123'; pkill -f pages_server.py; pkill -f soffice.bin
mkdir -p ~/Documents; rm -rf ~/Documents/reports ~/Documents/sales.* ~/Documents/*.pdf /tmp/chk
gsettings set org.gnome.desktop.interface color-scheme default
: >/tmp/http.log; : >/tmp/pages.log; : >/tmp/forms.log
open() { setsid -f "$@" >>"${LOG:-/dev/null}" 2>&1 </dev/null; }
case "$1" in
calc) open gnome-calculator ;;
files) open nautilus "$HOME" ;;
settings) open gnome-control-center ;;
firefox) cd /tmp; LOG=/tmp/http.log open python3 -m http.server 8123 --bind 127.0.0.1; open firefox ;;
office) printf 'item,units,revenue\nA,12,1200\nB,10,850\nC,15,1430\nD,9,990\nE,18,1760\nF,22,2310\n' >~/Documents/sales.csv ;;
pages) cd /tmp; open python3 /tmp/pages_server.py /tmp/pages; open firefox http://localhost:8124/shop.html ;;
*) echo "usage: $0 calc|files|settings|firefox|pages|office" >&2; exit 2 ;;
esac
sleep "${2:-4}"
