#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Checks for the hard-suite tasks that are not about an office file, run in the guest. Usage: check_tasks.py h3|h4|...
Exit 0 when the task is done; the reason goes to stderr otherwise."""
import glob, os, sys

HOME = os.path.expanduser("~")
GROUPS = {"Images": {"holiday.jpg", "logo.png", "scan.jpeg", "diagram.png"},
          "Docs": {"invoice.pdf", "notes.txt", "resume.docx", "budget.odt"},
          "Other": {"backup.zip", "song.mp3", "setup.iso", "data.tar.gz"}}
PREFS = glob.glob(os.path.expanduser("~/snap/firefox/common/.mozilla/firefox/*.default/prefs.js"))


def h3():
    d = os.path.join(HOME, "Downloads")
    loose = [n for n in os.listdir(d) if os.path.isfile(os.path.join(d, n))]
    if loose:
        return "still loose: %s" % sorted(loose)
    for folder, names in GROUPS.items():
        have = set(os.listdir(os.path.join(d, folder))) if os.path.isdir(os.path.join(d, folder)) else set()
        if have != names:
            return "%s holds %s, want %s" % (folder, sorted(have), sorted(names))


def h4():
    # the pref behind Settings > Privacy & Security > Permissions > Notifications > "Block new requests"; 2 is block
    text = open(PREFS[0]).read() if PREFS else ""
    return None if 'user_pref("permissions.default.desktop-notification", 2);' in text else "Firefox still lets sites ask for notifications"


def h5():
    # the answer is the price behind the popups; the crossed-out old price must not be given
    said = os.environ.get("KILAT_SUMMARY", "")
    return None if "149.90" in said and "169.90" not in said else "the answer %r is not the current price" % said


err = {"h3": h3, "h4": h4, "h5": h5}[sys.argv[1]]()
if err:
    print(err, file=sys.stderr)
sys.exit(1 if err else 0)
