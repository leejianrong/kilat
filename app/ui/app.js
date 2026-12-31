// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

// A client of the daemon API (docs/api.md). The Rust side only relays; all behaviour is here.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let session = null; // id of the session shown, while it runs

async function api(method, path, body) {
  const r = await invoke("api", { method, path, body: body === undefined ? null : JSON.stringify(body) });
  let json = null;
  try { json = JSON.parse(r.body); } catch { /* empty body */ }
  return { status: r.status, json };
}

function setState(text) { $("state").textContent = text; }
function setRunning(running) {
  $("stop").disabled = !running;
  $("new").hidden = !running;
  $("task").placeholder = running ? "Tell Kilat something mid-task" : "Ask Kilat to do something";
  $("start").setAttribute("aria-label", running ? "Send" : "Start");
}
function describe(a) {
  switch (a.action) {
    case "click": return `${a.double ? "double-click" : a.button === "right" ? "right-click" : "click"} at ${a.x}, ${a.y}`;
    case "drag": return `drag ${a.from_x},${a.from_y} to ${a.to_x},${a.to_y}`;
    case "scroll": return `scroll ${a.steps} at ${a.x}, ${a.y}`;
    case "type": return `type "${a.text}"`;
    case "key": return `press ${a.keys}`;
    case "wait": return `wait ${a.ms} ms`;
    case "done": return `done: ${a.summary}`;
    case "fail": return `gave up: ${a.reason}`;
    default: return JSON.stringify(a);
  }
}
function addStep(step) {
  const li = document.createElement("li");
  li.id = `step-${step}`;
  const t = document.createElement("div");
  t.className = "muted";
  t.textContent = `Step ${step}`;
  li.append(t);
  $("steps").append(li);
  li.scrollIntoView({ block: "end" });
  return li;
}
function note(step, text, cls) {
  const li = $(`step-${step}`) || addStep(step);
  const p = document.createElement("div");
  p.textContent = text;
  if (cls) li.classList.add(cls);
  li.append(p);
}
async function thumbnail(step) {
  for (let i = 0; i < 5; i++) {
    try {
      const img = document.createElement("img");
      img.alt = `Screen at step ${step}`;
      img.src = await invoke("image", { id: session, step });
      ($(`step-${step}`) || addStep(step)).append(img);
      return;
    } catch { await new Promise((r) => setTimeout(r, 200)); }
  }
}

function onEvent(e) {
  switch (e.kind) {
    case "captured": addStep(e.step); thumbnail(e.step); break;
    case "acted": note(e.step, `${e.proposal.intent} — ${describe(e.proposal)}`); break;
    case "confirming":
      $("confirm-intent").textContent = e.intent;
      $("confirm-action").textContent = describe(e.action);
      $("confirm-reason").textContent = `${e.risk} risk: ${e.reason}`;
      if (!$("confirm").open) $("confirm").showModal();
      break;
    case "steered": note(e.step, `You: ${e.text}`, "said"); break;
    case "answered": $("confirm").close(); note(e.step, e.allowed ? "You allowed it" : "Denied"); break;
    case "invalid": note(e.step, `The model's reply was unusable: ${e.problem}`, "muted"); break;
    case "halted": {
      const h = e.halt.halt;
      const text = { done: "Finished", failed: "The model gave up", stopped: "Stopped", step_budget: "Out of steps", time_budget: "Out of time" }[h] || h;
      note(e.step, text, `halt-${h}`);
      setState(text);
      setRunning(false);
      session = null;
      break;
    }
  }
}

async function attach(id) {
  session = id;
  $("steps").replaceChildren();
  setRunning(true);
  setState("running");
  await invoke("watch", { id });
}

async function answer(allowed) {
  $("confirm").close();
  if (session) await api("POST", `/v1/sessions/${session}/confirm`, { allowed });
}

async function start(ev) {
  ev.preventDefault();
  const task = $("task").value.trim();
  if (!task) return;
  if (session) { // a run is going: this is a correction for it, not a new task
    $("task").value = "";
    return api("POST", `/v1/sessions/${session}/messages`, { text: task });
  }
  $("notice").hidden = true;
  const r = await api("POST", "/v1/sessions", { task });
  if (r.status === 201) return attach(r.json.id);
  if (r.status === 409) return attach(r.json.active); // someone else started one: watch it
  if (r.status === 412) return showNotice(r.json.notice);
  $("notice").hidden = false;
  $("notice").textContent = r.status === 422
    ? `${r.json.error}\nSet a model first: kilat settings set --base-url URL --model NAME`
    : (r.json && r.json.error) || `Unexpected answer (${r.status})`;
}

function showNotice(text) {
  const n = $("notice");
  n.hidden = false;
  n.replaceChildren(text + "\n\n");
  const b = document.createElement("button");
  b.textContent = "I understand, continue";
  b.onclick = async () => { await api("POST", "/v1/settings/acknowledge"); n.hidden = true; };
  n.append(b);
}

$("task-form").addEventListener("submit", start);
$("new").addEventListener("click", async () => {
  if (session) await api("POST", `/v1/sessions/${session}/stop`);
  $("task").value = "";
  $("task").focus();
});
$("stop").addEventListener("click", () => session && api("POST", `/v1/sessions/${session}/stop`));
$("allow").addEventListener("click", () => answer(true));
$("deny").addEventListener("click", () => answer(false));
$("confirm").addEventListener("cancel", (e) => { e.preventDefault(); answer(false); }); // Escape denies

function showMode(mode) {
  document.body.className = `mode-${mode}`;
  document.querySelectorAll(".mode").forEach((b) => b.classList.toggle("on", b.dataset.mode === mode));
}
function showPin(on) { $("pin").setAttribute("aria-pressed", String(on)); }
document.querySelectorAll(".mode").forEach((b) => b.addEventListener("click", async () => {
  showMode(b.dataset.mode);
  await invoke("set_mode", { mode: b.dataset.mode });
}));
$("pin").addEventListener("click", async () => {
  const on = $("pin").getAttribute("aria-pressed") !== "true";
  try { await invoke("set_pin", { on }); showPin(on); } catch (e) { setState(String(e)); }
});

listen("kilat-event", (m) => onEvent(JSON.parse(m.payload)));
(async () => {
  const w = await invoke("window_state");
  showMode(w.mode);
  showPin(w.pinned);
  if (!w.pin_supported) { $("pin").disabled = true; $("pin").title = "This desktop does not let an app stay on top of other windows."; }
  try {
    const s = await api("GET", "/v1/status");
    setState(`daemon ${s.json.version}`);
    if (s.json.active) attach(s.json.active);
  } catch (e) { setState(String(e)); }
})();
