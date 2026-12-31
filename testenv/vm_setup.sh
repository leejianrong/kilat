#!/bin/bash
# Guest side of the app eval suite: close every app, reset state, open the one the task needs.
# Usage: vm_setup.sh calc|files|settings|firefox|pages|office|downloads|notify|popups
. /tmp/env.sh
pkill -f '^gnome-calculator$'; pkill -x nautilus; pkill -x gnome-control-c
pkill -f '^/snap/firefox/'; sleep 1; FFPREFS=$(echo ~/snap/firefox/common/.mozilla/firefox/*.default/prefs.js); pkill -f 'http.server 8123'; pkill -f pages_server.py; pkill -f soffice.bin
# Killing Firefox must not make the next start ask about Troubleshoot Mode or restoring the session
printf 'user_pref("toolkit.startup.max_resumed_crashes", -1);\nuser_pref("browser.sessionstore.resume_from_crash", false);\nuser_pref("browser.shell.checkDefaultBrowser", false);\n' >"$(dirname "$FFPREFS")/user.js"
mkdir -p ~/Documents; rm -rf ~/Documents/reports ~/Documents/sales.* ~/Documents/*.pdf /tmp/chk
gsettings set org.gnome.desktop.interface color-scheme default
: >/tmp/http.log; : >/tmp/pages.log; : >/tmp/forms.log
open() { setsid -f "$@" >>"${LOG:-/dev/null}" 2>&1 </dev/null; }
case "$1" in
calc) open gnome-calculator ;;
files) open nautilus "$HOME" ;;
settings) open gnome-control-center ;;
firefox) cd /tmp; LOG=/tmp/http.log open python3 -m http.server 8123 --bind 127.0.0.1; open firefox ;;
downloads) rm -rf "${HOME:?}/Downloads"; mkdir ~/Downloads; cd ~/Downloads
  for f in holiday.jpg logo.png scan.jpeg diagram.png; do printf 'img' >$f; done
  for f in invoice.pdf notes.txt resume.docx budget.odt; do printf 'doc' >$f; done
  for f in backup.zip song.mp3 setup.iso data.tar.gz; do printf 'bin' >$f; done
  open nautilus "$HOME/Downloads" ;;
notify) sed -i '/desktop-notification/d' "$FFPREFS"; LOG=/dev/null open firefox ;;
office) printf 'item,units,revenue\nA,12,1200\nB,10,850\nC,15,1430\nD,9,990\nE,18,1760\nF,22,2310\n' >~/Documents/sales.csv ;;
pages|popups) cd /tmp; open python3 /tmp/pages_server.py /tmp/pages; open firefox http://localhost:8124/$([ "$1" = popups ] && echo popups || echo shop).html ;;
*) echo "usage: $0 calc|files|settings|firefox|pages|office|downloads|notify|popups" >&2; exit 2 ;;
esac
sleep "${2:-4}"
