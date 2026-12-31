#!/bin/bash
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
# One time, on a running Ubuntu VM: install what the hard suite needs (LibreOffice, Thunderbird, Mailpit), then
# `vm.sh snapshot` so every later `up` has them. Usage: vm_provision_hard.sh   (VM must be up; needs guest internet)
set -euo pipefail
cd "$(dirname "$0")"
MAILPIT=${MAILPIT_VERSION:-v1.21.8}
./vm.sh sh "sudo systemctl disable --now unattended-upgrades apt-daily.timer apt-daily-upgrade.timer >/dev/null 2>&1; true" # it holds the dpkg lock after a restore
./vm.sh sh "sudo apt-get update -qq && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq libreoffice-calc libreoffice-writer libreoffice-impress evince poppler-utils python3-openpyxl libreoffice-gtk3"
./vm.sh sh "snap list thunderbird >/dev/null 2>&1 || sudo snap install thunderbird"
./vm.sh sh "test -x /usr/local/bin/mailpit || { curl -fsSL https://github.com/axllent/mailpit/releases/download/$MAILPIT/mailpit-linux-amd64.tar.gz | sudo tar -xz -C /usr/local/bin mailpit; }"
./vm.sh sh "soffice --version; thunderbird --version; mailpit version | head -1; pdftotext -v 2>&1 | head -1"
# no upgrade prompt (it would cover the screen in every restore); LibreOffice needs its gtk3 plugin on Wayland
./vm.sh sh "sudo sed -i 's/^Prompt=.*/Prompt=never/' /etc/update-manager/release-upgrades; pkill -f '[c]heck-new-release'; pkill -f '[s]office.bin'; pkill -x gnome-control-c; true"
./vm.sh snapshot
