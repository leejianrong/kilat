#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Checks for the LibreOffice hard tasks, run in the guest. Usage: check_office.py h1|h2. Exit 0 when the task is done."""
import csv, glob, os, re, subprocess, sys, zipfile

DOCS = os.path.expanduser("~/Documents")


def h1():
    x = os.path.join(DOCS, "sales.xlsx")
    if not os.path.exists(x):
        return "no sales.xlsx in Documents"
    z = zipfile.ZipFile(x)
    if not re.search("<(c:)?barChart", "".join(z.read(n).decode() for n in z.namelist() if n.startswith("xl/charts/chart"))):
        return "no bar chart in the workbook"
    # a separate profile so the check works while the user's Calc is still open; LibreOffice recalculates formulas
    subprocess.run(["soffice", "-env:UserInstallation=file:///tmp/lo-check", "--headless", "--convert-to", "csv", "--outdir", "/tmp/chk", x],
                   check=True, capture_output=True, timeout=120)
    rows = list(csv.reader(open("/tmp/chk/sales.csv")))
    return None if rows and len(rows[0]) > 4 and rows[0][4].replace(",", "").split(".")[0] == "8540" else "E1 is not 8540"


def h2():
    pdfs = sorted(glob.glob(os.path.join(DOCS, "*.pdf")), key=os.path.getmtime)
    if not pdfs:
        return "no PDF in Documents"
    lines = [l.strip() for l in subprocess.run(["pdftotext", "-layout", pdfs[-1], "-"], capture_output=True, text=True).stdout.splitlines() if l.strip()]
    if not lines or lines[0] != "Friday lunch":
        return "first line is not the heading"
    bullets = [l.lstrip("•-·* ").strip() for l in lines[1:] if l[0] in "•-·*"]
    return None if bullets[:3] == ["Pizza", "Salad", "Dessert"] else "bullets are %r" % bullets


err = {"h1": h1, "h2": h2}[sys.argv[1]]()
if err:
    print(err, file=sys.stderr)
sys.exit(1 if err else 0)
