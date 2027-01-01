// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

// A client of the daemon API (docs/api.md). The Rust side only relays; all behaviour is here.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let session = null; // id of the session shown, while it runs
let mode = "full";
let restoreMode = null; // the pill makes room for the question, then goes back
let askedAt = 0;
let price = null; // dollars per task from the cap box, or null for no cap

async function api(method, path, body) {
  const r = await invoke("api", { method, path, body: body === undefined ? null : JSON.stringify(body) });
  let json = null;
  try { json = JSON.parse(r.body); } catch { /* empty body */ }
  return { status: r.status, json };
}

function setState(text) { $("state").textContent = text; }
async function showSpend() {
  if (!session) return;
  const { json } = await api("GET", `/v1/sessions/${session}`);
  if (!json || !json.usage) return;
  const tok = json.usage.prompt_tokens + json.usage.completion_tokens;
  const k = tok >= 1000 ? `${(tok / 1000).toFixed(1)}k` : `${tok}`;
  $("spend").textContent = json.cost == null ? `${k} tok` : `${k} tok · ${(json.cost * 100).toFixed(2)}¢`;
}
function setRunning(running) {
  $("model").disabled = running;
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
    case "ask": return `asks: ${a.question}`;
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
    case "acted": showSpend(); note(e.step, `${e.proposal.intent} — ${describe(e.proposal)}`); break;
    case "confirming":
      ask(e);
      $("confirm-intent").textContent = e.intent;
      $("confirm-action").textContent = describe(e.action);
      $("confirm-reason").textContent = `${e.risk} risk: ${e.reason}`;
      break;
    case "steered": note(e.step, `You: ${e.text}`, "said"); break;
    case "answered": closeAsk(); note(e.step, e.allowed ? "You allowed it" : "Denied"); break;
    case "invalid": note(e.step, `The model's reply was unusable: ${e.problem}`, "muted"); break;
    case "halted": {
      const h = e.halt.halt;
      const text = { done: "Finished", failed: "The model gave up", stopped: "Stopped", asked: "Waiting for your answer", step_budget: "Out of steps", time_budget: "Out of time", cost_budget: "Hit the cost cap" }[h] || h;
      note(e.step, h === "asked" ? `${text}: ${e.halt.detail}` : text, `halt-${h}`);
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

const target = (a) => a.action === "drag" ? [a.from_x, a.from_y] : "x" in a ? [a.x, a.y] : null;

// The held action's target, zoomed from the screenshot the model saw, with a ring on it.
async function drawCrop(e) {
  const canvas = $("confirm-crop"), at = target(e.action);
  canvas.hidden = !at;
  if (!at) return;
  const img = new Image();
  img.src = await invoke("image", { id: session, step: e.step });
  await img.decode();
  const [x, y] = e.grid ? [at[0] / e.grid * img.width, at[1] / e.grid * img.height] : at;
  const w = Math.min(img.width, 400), h = Math.round(w * canvas.height / canvas.width);
  const sx = Math.max(0, Math.min(img.width - w, x - w / 2)), sy = Math.max(0, Math.min(img.height - h, y - h / 2));
  const k = canvas.width / w, c = canvas.getContext("2d");
  c.drawImage(img, sx, sy, w, h, 0, 0, canvas.width, canvas.height);
  c.lineWidth = 3;
  for (const [r, col] of [[20, "#141a2b"], [18, "#f5c518"]]) {
    c.strokeStyle = col;
    c.beginPath();
    c.arc((x - sx) * k, (y - sy) * k, r, 0, 2 * Math.PI);
    c.stroke();
  }
}

async function ask(e) {
  if (mode === "pill") { restoreMode = "pill"; await setMode("chat"); }
  askedAt = Date.now();
  if (!$("confirm").open) { $("confirm").showModal(); $("confirm").focus(); }
  drawCrop(e).catch(() => { $("confirm-crop").hidden = true; });
}

function closeAsk() {
  $("confirm").close();
  if (restoreMode) { const m = restoreMode; restoreMode = null; setMode(m); }
}

async function answer(allowed) {
  closeAsk();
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
  const cap = parseFloat($("cap").value);
  localStorage.setItem("cap", $("cap").value);
  $("spend").textContent = "0 tok";
  const r = await api("POST", "/v1/sessions", cap > 0 ? { task, max_cost: cap } : { task });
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

async function loadModels() {
  const { json } = await api("GET", "/v1/settings");
  if (!json) return;
  const names = [...new Set([json.model, ...Object.keys(json.profiles || {})].filter(Boolean))];
  $("model").replaceChildren(...names.map((n) => Object.assign(document.createElement("option"), { value: n, textContent: n, selected: n === json.model })));
}
$("model").addEventListener("change", () => api("PUT", "/v1/settings", { model: $("model").value }));
$("cap").value = localStorage.getItem("cap") || "";
$("task-form").addEventListener("submit", start);
$("new").addEventListener("click", async () => {
  if (session) await api("POST", `/v1/sessions/${session}/stop`);
  $("task").value = "";
  $("task").focus();
});
$("stop").addEventListener("click", () => session && api("POST", `/v1/sessions/${session}/stop`));
$("allow").addEventListener("click", () => answer(true));
$("deny").addEventListener("click", () => answer(false));
$("confirm").addEventListener("keydown", (ev) => {
  // A moment of grace, so an Enter typed into the chat just as the question opens cannot allow it.
  if (ev.key === "Enter" && Date.now() - askedAt > 600) { ev.preventDefault(); answer(true); }
});
$("confirm").addEventListener("cancel", (e) => { e.preventDefault(); answer(false); }); // Escape denies

function showMode(m) {
  mode = m;
  document.body.className = `mode-${m}`;
  document.querySelectorAll(".mode").forEach((b) => b.classList.toggle("on", b.dataset.mode === m));
}
async function setMode(m) {
  showMode(m);
  await invoke("set_mode", { mode: m });
}
function showPin(on) { $("pin").setAttribute("aria-pressed", String(on)); }
document.querySelectorAll(".mode").forEach((b) => b.addEventListener("click", async () => {
  await setMode(b.dataset.mode);
}));
$("pin").addEventListener("click", async () => {
  const on = $("pin").getAttribute("aria-pressed") !== "true";
  try { await invoke("set_pin", { on }); showPin(on); } catch (e) { setState(String(e)); }
});

// A run started from the CLI or another client shows up here too.
setInterval(async () => {
  if (session) return;
  try { const s = await api("GET", "/v1/status"); if (s.json.active && !session) attach(s.json.active); } catch { /* no daemon yet */ }
}, 2000);

listen("kilat-event", (m) => onEvent(JSON.parse(m.payload)));
(async () => {
  const w = await invoke("window_state");
  showMode(w.mode);
  showPin(w.pinned);
  if (!w.pin_supported) { $("pin").disabled = true; $("pin").title = "This desktop does not let an app stay on top of other windows."; }
  try {
    await loadModels();
    const s = await api("GET", "/v1/status");
    setState(`daemon ${s.json.version}`);
    if (s.json.active) attach(s.json.active);
  } catch (e) { setState(String(e)); }
})();
