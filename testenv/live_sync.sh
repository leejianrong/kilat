#!/bin/bash
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
# Usage: live_sync.sh RUN_DIR   (run in the background next to an eval in the VM; stop it with kill)
# Copies the guest's sessions into RUN_DIR/sessions every few seconds so `kilat dash` can show a run while it happens.
cd "$(dirname "$0")" || exit 1
while :; do ./vm.sh ssh 'cd /tmp/state/kilat && tar c sessions 2>/dev/null' 2>/dev/null | tar x -C "$1" 2>/dev/null; sleep 3; done
