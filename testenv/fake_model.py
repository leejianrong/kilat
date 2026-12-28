#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Stand-in for a vision model: an OpenAI-style endpoint that replies with a fixed script of actions.
Checks that every request carries a screenshot, so the run proves the frames really reach the model."""
import json
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

SCRIPT = [
    {"action": "click", "x": 640, "y": 400},
    {"action": "type", "text": "kilat was here"},
    {"action": "done", "summary": "typed the text"},
]
state = {"n": 0}


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        last_user = [m for m in body["messages"] if m["role"] == "user"][-1]
        has_image = any(p["type"] == "image_url" for p in last_user["content"])
        action = SCRIPT[min(state["n"], len(SCRIPT) - 1)] if has_image else {"action": "fail", "reason": "no screenshot sent"}
        state["n"] += 1
        reply = json.dumps({"choices": [{"message": {"content": json.dumps(action)}}]}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)

    def log_message(self, *args):
        pass


HTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
