#!/bin/bash
# The daemon API end to end on the real backend: start a session, stream events, hold and answer a risky action,
# reject a second start, fetch a screenshot, and stop a stuck run in under a second. Run inside the test container.
. /tmp/session.env
rm -f /tmp/sink.txt ~/.config/kilat/portal-token
export XDG_STATE_HOME=/tmp/state
/testenv/textsink.py >/tmp/sink.log 2>&1 &
/testenv/fake_model.py 8099 >/tmp/model.log 2>&1 &
kilat daemon >/tmp/daemon.log 2>&1 &
sleep 4
kilat settings acknowledge
/testenv/approve.sh 10 >/tmp/approve.log 2>&1 &   # answers the consent dialog the first session triggers
python3 - <<'PY'
import http.client, json, os, socket, sys, time

SOCK = os.path.join(os.environ["XDG_RUNTIME_DIR"], "kilat.sock")
class Conn(http.client.HTTPConnection):
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX); self.sock.connect(SOCK)
def call(method, path, body=None):
    c = Conn("daemon", timeout=90)
    c.request(method, path, json.dumps(body) if body is not None else None, {"Content-Type": "application/json"})
    r = c.getresponse(); data = r.read()
    return r.status, (json.loads(data) if data[:1] in (b"{", b"[") else data)
def start(task):
    code, body = call("POST", "/v1/sessions", {"task": task, "base_url": "http://127.0.0.1:8099/v1", "model": "fake", "no_tools": True})
    assert code == 201, (code, body); return body["id"]
def wait_ended(id, limit=90):
    t0 = time.time()
    while time.time() - t0 < limit:
        _, s = call("GET", f"/v1/sessions/{id}")
        if s["state"] == "ended": return s
        time.sleep(0.05)
    raise SystemExit(f"FAIL: {id} did not end")
def sink():
    try: return open("/tmp/sink.txt").read()
    except OSError: return ""
def reset():
    open("/tmp/sink.reset", "w").close(); time.sleep(1)
failed = []
def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name + (f" ({detail})" if detail and not ok else ""))
    if not ok: failed.append(name)

code, st = call("GET", "/v1/status")
check("status", code == 200 and st["active"] is None)

reset()
a = start('Click the text box in the window and type "from daemon".')
s = wait_ended(a)
check("a task runs through the daemon", s["halt"]["halt"] == "done" and "from daemon" in sink(), s)
code, img = call("GET", f"/v1/sessions/{a}/steps/1")
check("screenshot is served", code == 200 and img[:2] == b"\xff\xd8")
check("trace is written", os.path.exists(f"/tmp/state/kilat/sessions/{a}/trace.jsonl"))
c = Conn("daemon", timeout=30); c.request("GET", f"/v1/sessions/{a}/events"); body = c.getresponse().read().decode()
kinds = [json.loads(l[6:])["kind"] for l in body.splitlines() if l.startswith("data: ")]
check("event stream replays and closes", kinds[0] == "captured" and kinds[-1] == "halted", kinds)

reset()
b = start('delete: type "gone"')
code, body = call("POST", "/v1/sessions", {"task": "x", "base_url": "u", "model": "m"})
check("second start is rejected with the active id", code == 409 and body["active"] == b, (code, body))
for _ in range(200):  # the held action may not be waiting yet
    code, _ = call("POST", f"/v1/sessions/{b}/confirm", {"allowed": False})
    if code == 204: break
    time.sleep(0.05)
call("POST", f"/v1/sessions/{b}/stop")  # the scripted model would go on to the next action; this is about the first
wait_ended(b, 10)
check("a no leaves the screen untouched", code == 204 and "gone" not in sink(), (code, sink()))

reset()
d = start('delete: type "yes please"')
for _ in range(200):
    code, _ = call("POST", f"/v1/sessions/{d}/confirm", {"allowed": True})
    if code == 204: break
    time.sleep(0.1)
s = wait_ended(d)
check("a yes types it", "yes please" in sink(), sink())

e = start('slow: type "x"')
time.sleep(3)
t0 = time.time()
code, _ = call("POST", f"/v1/sessions/{e}/stop")
s = wait_ended(e, 5)
ms = int((time.time() - t0) * 1000)
check("stop ends a stuck run in under a second", code == 202 and s["halt"]["halt"] == "stopped" and ms < 1000, f"{ms} ms")
print(f"stop took {ms} ms")
sys.exit(1 if failed else 0)
PY
rc=$?
tail -3 /tmp/daemon.log
exit $rc
