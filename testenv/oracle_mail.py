#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""What a model that did the mail tasks right would have left behind, for the oracle run in the guest.
Usage: oracle_mail.py x4|x7. Sends through Mailpit's SMTP port; x4 also writes the calendar event (Thunderbird closed first)."""
import email.message, os, smtplib, sqlite3, subprocess, sys, time, uuid
from datetime import datetime, timezone

HOME = os.path.expanduser("~")


def send(subject, body, attach=None):
    m = email.message.EmailMessage()
    m["From"], m["To"], m["Subject"] = "kilat@example.test", "dana@example.test", subject
    m.set_content(body)
    if attach:
        m.add_attachment(open(attach).read(), filename=os.path.basename(attach))
    smtplib.SMTP("127.0.0.1", 1025).send_message(m)


def x4():
    subprocess.run(["pkill", "-f", "^/snap/thunderbird/"])
    time.sleep(3)
    start = int(datetime(2027, 1, 12, 15, 30, tzinfo=timezone.utc).timestamp()) * 1_000_000
    db = sqlite3.connect(HOME + "/snap/thunderbird/common/.thunderbird/kilat.default/calendar-data/local.sqlite")
    db.execute("insert into cal_events (cal_id, id, title, flags, event_start, event_end, event_start_tz, event_end_tz) values (?,?,?,?,?,?,?,?)",
               ("kilat-home", str(uuid.uuid4()), "Budget review", 4, start, start + 1800 * 1_000_000, "UTC", "UTC"))
    db.commit()
    send("Re: Budget review", "Hi Dana, Tuesday 12 January at 15:30 works. See you in the Atrium.")


def x7():
    for page in ("onboarding", "releases", "oncall"):
        subprocess.run(["curl", "-s", "-o", "/dev/null", "http://127.0.0.1:8124/wiki/%s.html" % page])
    p = HOME + "/Documents/summary.txt"
    open(p, "w").write("- New staff get a laptop on day one and a buddy for the first month.\n"
                       "- We ship every second Tuesday and a release needs two approvals.\n"
                       "- The on-call rota changes on Mondays and the primary answers pages within 10 minutes.\n")
    send("Wiki summary", "Hi Dana, the three-bullet summary is attached.", p)


{"x4": x4, "x7": x7}[sys.argv[1]]()
