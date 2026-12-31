#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Stand-in for a vision model: an OpenAI-style endpoint that replies with a fixed script of actions.
Checks that every request carries a screenshot, so the run proves the frames really reach the model.
The task text is the first user message."""
import json
import re
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

states = {}


def script_for(task):
    """Click the text box, then type each quoted string in the task, pressing Enter between them."""
    quoted = re.findall(r'"([^"]*)"', task)
    # A task that says "delete" stands in for a destructive step, so the gate has something to hold.
    risk = "destructive" if "delete" in task.lower() else "low"
    # "remove" holds the first click instead, so the question has a point on the screen to show.
    steps = [{"action": "click", "x": 640, "y": 400, "risk": "destructive" if "remove" in task.lower() else "none"}]
    for i, text in enumerate(quoted):
        if i:
            steps.append({"action": "key", "keys": "Enter", "risk": "none"})
        steps.append({"action": "type", "text": text, "risk": risk})
    return steps + [{"action": "done", "summary": "typed the text", "risk": "none"}]


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        # Lets a check see which key reached the model (the key itself is never logged elsewhere).
        with open("/tmp/model-auth.txt", "a") as f:
            f.write((self.headers.get("authorization") or "none") + "\n")
        last_user = [m for m in body["messages"] if m["role"] == "user"][-1]
        has_image = any(p["type"] == "image_url" for p in last_user["content"])
        if "safety checker" in body["messages"][0]["content"]:
            return self.reply({"verdict": "allow"})
        task = body["messages"][1]["content"][0]["text"]
        if "slow" in task:
            time.sleep(30)
        script = states.setdefault(task, script_for(task))
        action = script.pop(0) if has_image and script else {"action": "fail", "reason": "no screenshot or script"}
        action.setdefault("intent", "scripted")
        self.reply(action)

    def reply(self, obj):
        usage = {"prompt_tokens": 1000, "completion_tokens": 10}  # fixed, so checks can total it
        reply = json.dumps({"choices": [{"message": {"content": json.dumps(obj)}}], "usage": usage}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)

    def log_message(self, *args):
        pass


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
