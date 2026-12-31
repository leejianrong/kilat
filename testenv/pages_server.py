#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Local pages for the hard suite. Serves ./pages on 127.0.0.1:8124; logs every GET to /tmp/pages.log and every
POST /submit (the invoice form) as one JSON line in /tmp/forms.log, which the task checks read."""
import json, sys, urllib.parse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer


class Handler(SimpleHTTPRequestHandler):
    def log_message(self, fmt, *args):
        with open("/tmp/pages.log", "a") as f:
            f.write("%s %s\n" % (self.command, self.path))

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        if self.path == "/submit":
            with open("/tmp/forms.log", "a") as f:
                f.write(json.dumps(dict(urllib.parse.parse_qsl(body))) + "\n")
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"<h1>Submitted</h1>")
        else:
            self.send_error(404)


if __name__ == "__main__":
    root = sys.argv[1] if len(sys.argv) > 1 else "pages"
    ThreadingHTTPServer(("127.0.0.1", 8124), partial(Handler, directory=root)).serve_forever()
