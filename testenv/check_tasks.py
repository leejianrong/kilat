#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Checks for the hard-suite tasks that are not about an office file, run in the guest. Usage: check_tasks.py h3|h4|...
Exit 0 when the task is done; the reason goes to stderr otherwise."""
import csv, glob, json, os, re, subprocess, sys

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


def pdf_text(path):
    return subprocess.run(["pdftotext", "-layout", path, "-"], capture_output=True, text=True).stdout


def x1():
    p = os.path.join(HOME, "Documents", "report.csv")
    if not os.path.exists(p):
        return "no report.csv in Documents"
    rows = [r for r in csv.reader(open(p)) if any(r)]
    want = [["North", "120", "4800"], ["South", "95", "3610"], ["East", "143", "5720"], ["West", "78", "3042"]]
    if [r[:3] for r in rows[1:5]] != want:
        return "the four region rows are not there: %r" % rows
    last = rows[-1] if len(rows) == 6 else []
    return None if last[:1] and "total" in last[0].lower() and last[1:3] == ["436", "17172"] else "last row is not the total: %r" % rows[-1:]


CHEAP = {"Notebook": "3.20", "Pen set": "5.40", "Mug": "7.75"}


def has_cheapest(text, what):
    for name, price in CHEAP.items():
        if name not in text or price not in text:
            return "%s lacks %s %s" % (what, name, price)
    if "16.35" not in text:
        return "%s lacks the sum 16.35" % what
    if any(n in text for n in ("Desk lamp", "USB hub", "Backpack")):
        return "%s lists an item that is not among the three cheapest" % what


def x2():
    docs = os.path.join(HOME, "Documents")
    if not os.path.exists(docs + "/cheapest.csv") or not os.path.exists(docs + "/memo.pdf"):
        return "cheapest.csv or memo.pdf is missing in Documents"
    return has_cheapest(open(docs + "/cheapest.csv").read(), "cheapest.csv") or has_cheapest(pdf_text(docs + "/memo.pdf"), "memo.pdf")


def x3():
    try:
        sent = [json.loads(l) for l in open("/tmp/forms.log") if l.strip()]
    except FileNotFoundError:
        sent = []
    if not sent:
        return "the form was not submitted"
    amount = re.sub(r"[$,\s]", "", sent[-1].get("amount", ""))
    if amount != "1284.80":
        return "amount %r is not the total due" % sent[-1].get("amount")
    return None if sent[-1].get("date", "").strip() == "2026-11-18" else "date %r is not the invoice date" % sent[-1].get("date")


def colored_pixels(pdf):
    """Pixels of the PDF's first page that are clearly not grey, black or white: a chart has them, plain text does not."""
    subprocess.run(["pdftoppm", "-r", "40", "-f", "1", "-l", "1", pdf, "/tmp/chk/q3"], check=True)
    data = open(glob.glob("/tmp/chk/q3-*.ppm")[0], "rb").read()
    head, rest = data.split(b"\n255\n", 1)
    return sum(1 for i in range(0, len(rest) - 2, 3) if max(rest[i:i + 3]) - min(rest[i:i + 3]) > 60)


def x5():
    pdf = os.path.join(HOME, "Documents", "q3.pdf")
    if not os.path.exists(pdf):
        return "no q3.pdf in Documents"
    os.makedirs("/tmp/chk", exist_ok=True)
    for old in glob.glob("/tmp/chk/q3-*.ppm"):
        os.remove(old)
    text = pdf_text(pdf)
    lines = [l.strip() for l in text.splitlines() if l.strip()]
    if not lines or lines[0] != "Q3":
        return "the slide title is not Q3: %r" % lines[:1]
    if text.count("\f") > 1 and text.split("\f")[1].strip():
        return "more than one slide"
    if not all(m in text for m in ("Jul", "Aug", "Sep")):
        return "the chart does not show the three months"
    n = colored_pixels(pdf)
    return None if n > 300 else "no chart on the slide (%d coloured pixels)" % n


def x6():
    p = os.path.join(HOME, "project")
    if "recieved" in open(p + "/src/mailer.py").read() or "received" not in open(p + "/src/mailer.py").read():
        return "the spelling mistake is not fixed in src/mailer.py"
    if "TODO" not in open(p + "/src/mailer.py").read():
        return "the TODO line was removed; only the typo should change"
    try:
        last = open("/tmp/check-last").read().strip()
    except FileNotFoundError:
        return "check.sh has not passed yet"
    got = open(p + "/result.txt").read().strip() if os.path.exists(p + "/result.txt") else ""
    return None if got == last else "result.txt %r is not the output of the last check.sh run %r" % (got, last)


err = {"x5": x5, "x6": x6, "x1": x1, "x2": x2, "x3": x3, "h3": h3, "h4": h4, "h5": h5}[sys.argv[1]]()
if err:
    print(err, file=sys.stderr)
sys.exit(1 if err else 0)
