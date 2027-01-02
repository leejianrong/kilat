// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The local daemon (ADR-0002): the agent loop behind one `/v1` API on a Unix socket, with one active session.
//! The CLI and the UI are clients of this API. Nothing listens on a network port.

use crate::transport;
use kilat_core::{Live, Price};
use std::convert::Infallible;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path as UrlPath, State};
use axum::http::{header, StatusCode};
use axum::response::sse::{Event as Sse, KeepAlive};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
#[cfg(test)]
use kilat_core::Action;
use kilat_core::{Budget, Confirmer, Event, Halt, OpenAiConfig, Proposal};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{oneshot, watch, Notify};
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

use crate::fence::Fence;
use crate::settings::{self, Keys, Stored};

pub const MAX_STEPS: u32 = 30;
pub const MAX_TIME: u64 = 300;
pub const CONFIRM_TIMEOUT: u64 = 60;
pub const MAX_ACTIONS_PER_SEC: u32 = 2;
const KEEP_SESSIONS: usize = 50;

/// How long a run may take and how fast it may act. Shared by the CLI flags and the API body.
#[derive(Debug, Clone, Serialize, Deserialize, clap::Args)]
#[serde(default)]
pub struct Limits {
    /// Steps allowed per task.
    #[arg(long, default_value_t = MAX_STEPS)]
    pub max_steps: u32,
    /// Seconds allowed per task.
    #[arg(long, default_value_t = MAX_TIME)]
    pub max_time: u64,
    /// Seconds to wait for a yes before an action is treated as denied.
    #[arg(long, default_value_t = CONFIRM_TIMEOUT)]
    pub confirm_timeout: u64,
    /// Most actions started in any one second (0 for no limit).
    #[arg(long, default_value_t = MAX_ACTIONS_PER_SEC)]
    pub max_actions_per_sec: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_steps: MAX_STEPS,
            max_time: MAX_TIME,
            confirm_timeout: CONFIRM_TIMEOUT,
            max_actions_per_sec: MAX_ACTIONS_PER_SEC,
        }
    }
}

/// The body of `POST /v1/sessions`. `base_url` and `model` fall back to the saved settings when empty. The API key is
/// never part of it (skipped both ways): the daemon takes it from `KILAT_API_KEY` or the keyring.
#[derive(Clone, Serialize, Deserialize)]
pub struct RunRequest {
    pub task: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub no_tools: bool,
    /// The model answers with coordinates on a 1000x1000 grid, not in screenshot pixels.
    #[serde(default)]
    pub relative_coords: bool,
    /// Stop the task once the model calls have cost this many US dollars. Needs a price.
    #[serde(default)]
    pub max_cost: Option<f64>,
    /// US dollars per million tokens; filled from the model's profile when absent.
    #[serde(default)]
    pub price: Option<Price>,
    /// Ask the model how the run went once it ends (`kilat eval --debrief`).
    #[serde(default)]
    pub debrief: bool,
    /// Send the model an element list read off the screen (OCR and detector, on this machine) and no screenshot.
    #[serde(default)]
    pub text_only: bool,
    #[serde(flatten)]
    pub limits: Limits,
    #[serde(skip)]
    pub api_key: Option<String>,
}

impl std::fmt::Debug for RunRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunRequest")
            .field("task", &self.task)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl RunRequest {
    pub fn config(&self) -> OpenAiConfig {
        OpenAiConfig {
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            api_key: self.api_key.clone(),
            tool_calls: !self.no_tools,
            text_only: self.text_only,
            timeout: Duration::from_secs(60),
        }
    }

    pub fn budget(&self) -> Budget {
        Budget {
            max_steps: self.limits.max_steps,
            max_time: Duration::from_secs(self.limits.max_time),
            confirm_timeout: Duration::from_secs(self.limits.confirm_timeout),
            max_actions_per_sec: self.limits.max_actions_per_sec,
            relative_coords: self.relative_coords,
            max_cost: self.max_cost,
            price: self.price,
            debrief: self.debrief,
        }
    }
}

/// One run: its event log (replayed to every reader), its stop signal and the confirmation it may be waiting on.
pub struct Session {
    pub id: String,
    task: String,
    events: Mutex<Vec<Value>>,
    tick: watch::Sender<usize>,
    ended: AtomicBool,
    stop: Notify,
    pending: Mutex<Option<oneshot::Sender<bool>>>,
    /// Messages from the person going in and the usage total coming out, shared with the agent loop.
    pub live: Live,
    pub fence: Arc<Fence>,
    price: Option<Price>,
}

impl Session {
    fn new(
        id: String,
        task: String,
        fence: Arc<Fence>,
        price: Option<Price>,
        live: Live,
    ) -> Arc<Session> {
        Arc::new(Session {
            id,
            task,
            events: Mutex::new(Vec::new()),
            tick: watch::channel(0).0,
            ended: AtomicBool::new(false),
            stop: Notify::new(),
            pending: Mutex::new(None),
            live,
            fence,
            price,
        })
    }

    /// Appends an event for every reader. `ended` is set first, so a client that sees the final event can start again.
    pub fn record(&self, e: &Event) {
        if matches!(e, Event::Halted { .. }) {
            self.ended.store(true, Ordering::SeqCst);
        }
        let v = serde_json::to_value(e).unwrap_or(Value::Null);
        let mut log = self.events.lock().unwrap();
        log.push(v);
        self.tick.send_replace(log.len());
    }

    pub fn stop_signal(&self) -> &Notify {
        &self.stop
    }

    fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

/// Holds an action until a client answers on `/confirm`.
pub struct Ask(pub Arc<Session>);

impl Confirmer for Ask {
    async fn confirm(&self, _: &Proposal, _: &str) -> bool {
        let (tx, rx) = oneshot::channel();
        *self.0.pending.lock().unwrap() = Some(tx);
        rx.await.unwrap_or(false)
    }
}

pub type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Runs one session to its final event. The real one drives the computer; tests use a scripted one.
pub trait Launch: Send + Sync + 'static {
    fn launch(&self, req: RunRequest, session: Arc<Session>) -> Job;
}

/// Where settings and the key are kept; tests pass their own.
pub struct Env {
    pub keys: Box<dyn Keys>,
    pub settings_path: PathBuf,
    /// Fired by `POST /v1/shutdown` (and by tests) to end `serve`.
    pub quit: Arc<Notify>,
}

#[cfg(test)]
impl Env {
    pub fn for_test(acknowledged: bool) -> Env {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("kilat-env-{}-{n}", std::process::id()));
        let path = dir.join("settings.json");
        Stored {
            acknowledged,
            ..Stored::default()
        }
        .save(&path)
        .unwrap();
        Env {
            keys: Box::new(settings::MemoryKeys::default()),
            settings_path: path,
            quit: Arc::default(),
        }
    }
}

struct App {
    launcher: Box<dyn Launch>,
    keys: Box<dyn Keys>,
    settings_path: PathBuf,
    settings: Mutex<Stored>,
    active: Mutex<Option<Arc<Session>>>,
    sessions: Mutex<Vec<Arc<Session>>>,
    quit: Arc<Notify>,
    fence: Arc<Fence>,
}

type Shared = Arc<App>;

pub fn router(launcher: impl Launch, env: Env) -> Router {
    let app: Shared = Arc::new(App {
        launcher: Box::new(launcher),
        settings: Mutex::new(Stored::load(&env.settings_path)),
        keys: env.keys,
        settings_path: env.settings_path,
        active: Mutex::new(None),
        sessions: Mutex::new(Vec::new()),
        quit: env.quit,
        fence: Arc::default(),
    });
    Router::new()
        .route("/v1/status", get(status))
        .route("/v1/shutdown", post(shutdown))
        .route("/v1/fence", get(fence_events))
        .route("/v1/fence/ack", post(fence_ack))
        .route("/v1/settings", get(get_settings).put(put_settings))
        .route("/v1/settings/acknowledge", post(acknowledge))
        .route("/v1/sessions", post(start))
        .route("/v1/sessions/{id}", get(show))
        .route("/v1/sessions/{id}/events", get(events))
        .route("/v1/sessions/{id}/steps/{n}", get(screenshot))
        .route("/v1/sessions/{id}/confirm", post(confirm))
        .route("/v1/sessions/{id}/stop", post(stop))
        .route("/v1/sessions/{id}/messages", post(message))
        .with_state(app)
}

/// The id is the start time in ms, bumped past the newest so two quick starts never share one.
fn next_id(newest: Option<u128>, ms: u128) -> u128 {
    newest.map_or(ms, |n| ms.max(n + 1))
}

fn error(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({ "error": msg }))).into_response()
}

fn find(app: &App, id: &str) -> Option<Arc<Session>> {
    app.sessions
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.id == id)
        .cloned()
}

fn active_id(app: &App) -> Option<String> {
    let active = app.active.lock().unwrap();
    active.as_ref().filter(|s| !s.ended()).map(|s| s.id.clone())
}

async fn status(State(app): State<Shared>) -> Json<Value> {
    // `env_key` lets a client that has KILAT_API_KEY notice a daemon that was started without it.
    let env_key = std::env::var("KILAT_API_KEY").is_ok_and(|k| !k.is_empty());
    Json(
        json!({ "version": env!("CARGO_PKG_VERSION"), "active": active_id(&app), "env_key": env_key }),
    )
}

/// Ends the daemon, unless a session is running.
async fn shutdown(State(app): State<Shared>) -> Response {
    if active_id(&app).is_some() {
        return error(StatusCode::CONFLICT, "a session is running");
    }
    app.quit.notify_one();
    StatusCode::ACCEPTED.into_response()
}

async fn start(State(app): State<Shared>, Json(mut req): Json<RunRequest>) -> Response {
    if req.task.trim().is_empty() {
        return error(StatusCode::BAD_REQUEST, "the task is empty");
    }
    if let Some(id) = active_id(&app) {
        let body = json!({ "error": "a session is already running", "active": id });
        return (StatusCode::CONFLICT, Json(body)).into_response();
    }
    let stored = app.settings.lock().unwrap().clone();
    if !stored.acknowledged {
        let body =
            json!({ "error": "privacy_not_acknowledged", "notice": settings::PRIVACY_NOTICE });
        return (StatusCode::PRECONDITION_FAILED, Json(body)).into_response();
    }
    let pick = |asked: &str, saved: &Option<String>, default: &str| {
        Some(asked)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .or_else(|| saved.clone())
            .unwrap_or_else(|| default.to_owned())
    };
    req.base_url = pick(&req.base_url, &stored.base_url, settings::DEFAULT_BASE_URL);
    req.model = pick(&req.model, &stored.model, "");
    req.no_tools |= stored.no_tools;
    if req.model.is_empty() {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "no model is set: run `kilat settings set --model NAME`",
        );
    }
    if let Some(p) = stored.profiles.get(&req.model) {
        req.no_tools |= p.no_tools;
        req.relative_coords |= p.relative_coords;
        if let (None, Some(input), Some(output)) = (req.price, p.price_in, p.price_out) {
            req.price = Some(Price { input, output });
        }
    }
    if req.max_cost.is_some() && req.price.is_none() {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "a cost cap needs a price: `kilat settings profile MODEL --price-in X --price-out Y` (dollars per million tokens)",
        );
    }
    let resolved = Stored {
        base_url: Some(req.base_url.clone()),
        model: Some(req.model.clone()),
        ..Stored::default()
    };
    if let Err(e) = resolved.validate() {
        return error(StatusCode::UNPROCESSABLE_ENTITY, &e);
    }
    req.api_key = std::env::var("KILAT_API_KEY")
        .ok()
        .filter(|k| !k.is_empty());
    if req.api_key.is_none() && stored.key_stored {
        match app.keys.get().await {
            Ok(Some(k)) => req.api_key = Some(k),
            Ok(None) => {
                return error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "the saved API key is missing from the keyring: set it again",
                )
            }
            Err(e) => return error(StatusCode::SERVICE_UNAVAILABLE, &e),
        }
    }
    let mut live = Live::default();
    if req.text_only {
        // Loads the models (a download on the very first run) before the session starts, so a failure is a plain error.
        match tokio::task::spawn_blocking(|| kilat_ocr::shared_screen(4, tree_source())).await {
            Ok(Ok(screen)) => {
                live.perceiver = Some(Box::new(screen));
                live.text_only = true;
            }
            Ok(Err(e)) => {
                return error(StatusCode::SERVICE_UNAVAILABLE, &format!("text mode: {e}"))
            }
            Err(e) => return error(StatusCode::SERVICE_UNAVAILABLE, &format!("text mode: {e}")),
        }
    }
    let session = {
        let mut active = app.active.lock().unwrap();
        if let Some(s) = active.as_ref().filter(|s| !s.ended()) {
            let body = json!({ "error": "a session is already running", "active": s.id });
            return (StatusCode::CONFLICT, Json(body)).into_response();
        }
        let mut all = app.sessions.lock().unwrap();
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let newest = all.iter().filter_map(|s| s.id.parse::<u128>().ok()).max();
        let id = next_id(newest, ms);
        let s = Session::new(
            id.to_string(),
            req.task.clone(),
            app.fence.clone(),
            req.price,
            live,
        );
        *active = Some(s.clone());
        all.push(s.clone());
        if all.len() > KEEP_SESSIONS {
            all.remove(0);
        }
        s
    };
    let job = app.launcher.launch(req, session.clone());
    let watcher = session.clone();
    tokio::spawn(async move {
        // A crash or a run that forgot its last event must not leave the daemon thinking a session is active.
        let crashed = tokio::spawn(job).await.is_err();
        if !watcher.ended() {
            let why = if crashed {
                "the run crashed"
            } else {
                "the run ended without a result"
            };
            watcher.record(&Event::Halted {
                step: 0,
                halt: Halt::Failed(why.into()),
            });
        }
    });
    (StatusCode::CREATED, Json(json!({ "id": session.id }))).into_response()
}

async fn get_settings(State(app): State<Shared>) -> Json<Value> {
    let s = app.settings.lock().unwrap().clone();
    let mut body = json!({
        "base_url": s.base_url, "model": s.model, "no_tools": s.no_tools,
        "has_key": s.key_stored, "acknowledged": s.acknowledged, "profiles": s.profiles,
    });
    if !s.acknowledged {
        body["privacy_notice"] = json!(settings::PRIVACY_NOTICE);
    }
    Json(body)
}

/// Absent fields stay as they are. `api_key` is write-only: a value saves it in the keyring, an empty string removes it.
#[derive(Deserialize)]
struct SettingsBody {
    base_url: Option<String>,
    model: Option<String>,
    no_tools: Option<bool>,
    api_key: Option<String>,
    /// Changes one model's profile: `{ "model": "x", "relative_coords": true }`; absent flags stay as they are.
    profile: Option<ProfileBody>,
}

#[derive(Deserialize)]
struct ProfileBody {
    model: String,
    relative_coords: Option<bool>,
    no_tools: Option<bool>,
    price_in: Option<f64>,
    price_out: Option<f64>,
}

async fn put_settings(State(app): State<Shared>, Json(b): Json<SettingsBody>) -> Response {
    let mut new = app.settings.lock().unwrap().clone();
    let blank_is_none = |v: String| Some(v).filter(|v| !v.trim().is_empty());
    if let Some(v) = b.base_url {
        new.base_url = blank_is_none(v);
    }
    if let Some(v) = b.model {
        new.model = blank_is_none(v);
    }
    new.no_tools = b.no_tools.unwrap_or(new.no_tools);
    if let Some(p) = b.profile {
        let saved = new.profiles.entry(p.model).or_default();
        saved.relative_coords = p.relative_coords.unwrap_or(saved.relative_coords);
        saved.no_tools = p.no_tools.unwrap_or(saved.no_tools);
        saved.price_in = p.price_in.or(saved.price_in);
        saved.price_out = p.price_out.or(saved.price_out);
    }
    if let Err(e) = new.validate() {
        return error(StatusCode::UNPROCESSABLE_ENTITY, &e);
    }
    match b.api_key.as_deref() {
        Some("") => match app.keys.delete().await {
            Ok(()) => new.key_stored = false,
            Err(e) => return error(StatusCode::SERVICE_UNAVAILABLE, &e),
        },
        Some(key) => match app.keys.set(key).await {
            Ok(()) => new.key_stored = true,
            Err(e) => return error(StatusCode::SERVICE_UNAVAILABLE, &e),
        },
        None => {}
    }
    save_settings(&app, new)
}

async fn acknowledge(State(app): State<Shared>) -> Response {
    let mut new = app.settings.lock().unwrap().clone();
    new.acknowledged = true;
    save_settings(&app, new)
}

fn save_settings(app: &App, new: Stored) -> Response {
    match new.save(&app.settings_path) {
        Ok(()) => {
            *app.settings.lock().unwrap() = new;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

async fn show(State(app): State<Shared>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(s) = find(&app, &id) else {
        return error(StatusCode::NOT_FOUND, "no such session");
    };
    let log = s.events.lock().unwrap();
    let halt = log
        .iter()
        .rev()
        .find(|e| e["kind"] == "halted")
        .map(|e| e["halt"].clone());
    let body = json!({
        "id": s.id, "task": s.task, "state": if s.ended() { "ended" } else { "running" },
        "events": log.len(), "halt": halt, "usage": s.live.meter.snapshot(),
        "cost": s.price.map(|p| p.cost(&s.live.meter.snapshot())),
    });
    Json(body).into_response()
}

/// Server-sent events: every event of the session from the start, then live ones, ending after the final one.
/// What the companion window hears: `capture` and `act` to step aside, `clear` to come back.
async fn fence_events(State(app): State<Shared>) -> Response {
    let rx = app.fence.listen();
    let stream = tokio_stream::wrappers::BroadcastStream::new(rx)
        .filter_map(|m| m.ok())
        .map(|phase| Ok::<_, Infallible>(Sse::default().data(phase)));
    axum::response::Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn fence_ack(State(app): State<Shared>) -> StatusCode {
    app.fence.ack.notify_waiters();
    StatusCode::NO_CONTENT
}

async fn events(State(app): State<Shared>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(s) = find(&app, &id) else {
        return error(StatusCode::NOT_FOUND, "no such session");
    };
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    let mut changed = s.tick.subscribe();
    tokio::spawn(async move {
        let mut sent = 0;
        loop {
            let batch: Vec<Value> = s.events.lock().unwrap()[sent..].to_vec();
            sent += batch.len();
            let last = batch.iter().any(|v| v["kind"] == "halted");
            for v in batch {
                if tx
                    .send(Ok::<_, Infallible>(Sse::default().data(v.to_string())))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            if last || changed.changed().await.is_err() {
                return;
            }
        }
    });
    axum::response::Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn screenshot(
    State(app): State<Shared>,
    UrlPath((id, n)): UrlPath<(String, u32)>,
) -> Response {
    let Some(s) = find(&app, &id) else {
        return error(StatusCode::NOT_FOUND, "no such session");
    };
    let path = crate::state_dir()
        .join("sessions")
        .join(&s.id)
        .join(format!("step-{n}.jpg"));
    match std::fs::read(path) {
        Ok(bytes) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
        Err(_) => error(StatusCode::NOT_FOUND, "no screenshot for that step"),
    }
}

#[derive(Deserialize)]
struct Answer {
    allowed: bool,
}

async fn confirm(
    State(app): State<Shared>,
    UrlPath(id): UrlPath<String>,
    Json(a): Json<Answer>,
) -> Response {
    let Some(s) = find(&app, &id) else {
        return error(StatusCode::NOT_FOUND, "no such session");
    };
    let waiting = s.pending.lock().unwrap().take();
    match waiting.map(|tx| tx.send(a.allowed)) {
        Some(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        _ => error(StatusCode::CONFLICT, "nothing is waiting for an answer"),
    }
}

#[derive(Deserialize)]
struct Say {
    text: String,
}

/// Adds a message from the person to a running session; the model sees it with the next screenshot.
async fn message(
    State(app): State<Shared>,
    UrlPath(id): UrlPath<String>,
    Json(say): Json<Say>,
) -> Response {
    let Some(s) = find(&app, &id) else {
        return error(StatusCode::NOT_FOUND, "no such session");
    };
    if s.ended() {
        return error(StatusCode::CONFLICT, "the session has ended");
    }
    let text = say.text.trim();
    if text.is_empty() {
        return error(StatusCode::BAD_REQUEST, "empty message");
    }
    s.live.steer.lock().unwrap().push(text.to_owned());
    StatusCode::ACCEPTED.into_response()
}

async fn stop(State(app): State<Shared>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(s) = find(&app, &id) else {
        return error(StatusCode::NOT_FOUND, "no such session");
    };
    if s.ended() {
        return error(StatusCode::CONFLICT, "the session has already ended");
    }
    s.stop.notify_one();
    StatusCode::ACCEPTED.into_response()
}

pub fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(crate::state_dir)
        .join("kilat.sock")
}

/// Listens on `path` (this user only) until SIGTERM or Ctrl-C. Refuses to start if another daemon answers there.
pub async fn serve(path: &Path, launcher: impl Launch, env: Env) -> Result<(), String> {
    if transport::connect(path).await.is_ok() {
        return Err(format!(
            "a daemon is already listening on {}",
            path.display()
        ));
    }
    transport::cleanup(path);
    std::fs::create_dir_all(path.parent().unwrap_or(path)).map_err(|e| e.to_string())?;
    let listener = transport::listen(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let quit = crate::control::stop_signal()?;
    let asked = env.quit.clone();
    eprintln!("kilat daemon listening on {}", path.display());
    let served = tokio::select! {
        r = axum::serve(listener, router(launcher, env)) => r.map_err(|e| e.to_string()),
        () = quit.notified() => Ok(()),
        () = asked.notified() => Ok(()),
    };
    transport::cleanup(path);
    served
}

#[cfg(test)]
/// Scripted run: takes a step, asks about a risky action, then finishes. Honours stop at either wait.
pub(crate) struct Scripted;

#[cfg(test)]
impl Launch for Scripted {
    fn launch(&self, req: RunRequest, s: Arc<Session>) -> Job {
        Box::pin(async move {
            s.record(&Event::Captured {
                step: 1,
                jpeg: vec![],
            });
            if req.task == "steer" {
                let said = loop {
                    if let Some(t) = s.live.steer.lock().unwrap().pop() {
                        break t;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                };
                s.record(&Event::Steered {
                    step: 2,
                    text: said,
                });
                s.record(&Event::Halted {
                    step: 2,
                    halt: Halt::Done("ok".into()),
                });
                return;
            }
            if req.task == "plain" {
                s.live
                    .meter
                    .add(&json!({"usage": {"prompt_tokens": 100, "completion_tokens": 5}}));
                s.record(&Event::Halted {
                    step: 1,
                    halt: Halt::Done("ok".into()),
                });
                return;
            }
            let proposal = Proposal {
                id: None,
                intent: req.task.clone(),
                risk: kilat_core::Risk::Destructive,
                action: Action::Done {
                    summary: "ok".into(),
                },
            };
            s.record(&Event::Confirming {
                step: 1,
                intent: req.task,
                risk: proposal.risk,
                action: proposal.action.clone(),
                reason: "test".into(),
                grid: None,
            });
            let ask = Ask(s.clone());
            let allowed = tokio::select! {
                a = ask.confirm(&proposal, "test") => a,
                () = s.stop_signal().notified() => {
                    s.record(&Event::Halted { step: 1, halt: Halt::Stopped });
                    return;
                }
            };
            s.record(&Event::Answered { step: 1, allowed });
            s.record(&Event::Halted {
                step: 1,
                halt: Halt::Done("ok".into()),
            });
        })
    }
}

/// The accessibility tree, where the platform has one we read (AT-SPI on Linux). `KILAT_NO_TREE=1` turns it off, to
/// compare a run with and without it.
fn tree_source() -> Option<Box<dyn kilat_ocr::tree::TreeSource>> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("KILAT_NO_TREE").is_none() {
        return Some(Box::new(kilat_atspi::Atspi));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use tower::ServiceExt;

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, String) {
        let mut req = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(v) => {
                req = req.header(header::CONTENT_TYPE, "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
        let code = res.status();
        (
            code,
            String::from_utf8(
                to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap(),
        )
    }

    fn start_body(task: &str) -> Option<Value> {
        Some(json!({ "task": task, "base_url": "http://m/v1", "model": "m" }))
    }

    async fn start_ok(app: &Router, task: &str) -> String {
        start_ok_with(app, start_body(task).unwrap()).await
    }

    async fn start_ok_with(app: &Router, body: Value) -> String {
        let (code, body) = call(app, "POST", "/v1/sessions", Some(body)).await;
        assert_eq!(code, StatusCode::CREATED, "{body}");
        serde_json::from_str::<Value>(&body).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn wait_ended(app: &Router, id: &str) {
        for _ in 0..100 {
            let (_, body) = call(app, "GET", &format!("/v1/sessions/{id}"), None).await;
            if body.contains("\"ended\"") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("session {id} did not end");
    }

    #[tokio::test]
    async fn shutdown_ends_an_idle_daemon_but_not_a_busy_one() {
        let env = Env::for_test(true);
        let quit = env.quit.clone();
        let app = router(Scripted, env);
        let (_, status) = call(&app, "GET", "/v1/status", None).await;
        assert!(status.contains("\"env_key\":"), "{status}");
        let id = start_ok(&app, "busy").await;
        assert_eq!(
            call(&app, "POST", "/v1/shutdown", None).await.0,
            StatusCode::CONFLICT
        );
        call(&app, "POST", &format!("/v1/sessions/{id}/stop"), None).await;
        wait_ended(&app, &id).await;
        assert_eq!(
            call(&app, "POST", "/v1/shutdown", None).await.0,
            StatusCode::ACCEPTED
        );
        tokio::time::timeout(Duration::from_secs(1), quit.notified())
            .await
            .expect("quit was signalled");
    }

    #[tokio::test]
    async fn a_second_start_is_rejected_with_the_active_id_until_the_first_ends() {
        let app = router(Scripted, Env::for_test(true));
        let first = start_ok(&app, "one").await;
        let (code, body) = call(&app, "POST", "/v1/sessions", start_body("two")).await;
        assert_eq!(code, StatusCode::CONFLICT);
        assert!(body.contains(&first), "{body}");
        assert!(call(&app, "GET", "/v1/status", None)
            .await
            .1
            .contains(&first));

        assert_eq!(
            call(&app, "POST", &format!("/v1/sessions/{first}/stop"), None)
                .await
                .0,
            StatusCode::ACCEPTED
        );
        wait_ended(&app, &first).await;
        assert!(call(&app, "GET", "/v1/status", None)
            .await
            .1
            .contains("\"active\":null"));
        assert_eq!(
            call(&app, "POST", &format!("/v1/sessions/{first}/stop"), None)
                .await
                .0,
            StatusCode::CONFLICT
        );
        start_ok(&app, "three").await;
    }

    #[tokio::test]
    async fn confirm_answers_the_held_action_and_the_event_stream_replays_everything() {
        let app = router(Scripted, Env::for_test(true));
        let id = start_ok(&app, "delete it").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let uri = format!("/v1/sessions/{id}/confirm");
        let (code, _) = call(&app, "POST", &uri, Some(json!({ "allowed": false }))).await;
        assert_eq!(code, StatusCode::NO_CONTENT);
        wait_ended(&app, &id).await;
        assert_eq!(
            call(&app, "POST", &uri, Some(json!({ "allowed": true })))
                .await
                .0,
            StatusCode::CONFLICT
        );

        // A reader that arrives after the end still gets the whole log, and the stream closes by itself.
        let (code, stream) = call(&app, "GET", &format!("/v1/sessions/{id}/events"), None).await;
        assert_eq!(code, StatusCode::OK);
        let kinds: Vec<String> = stream
            .lines()
            .filter_map(|l| l.strip_prefix("data: "))
            .map(|d| {
                serde_json::from_str::<Value>(d).unwrap()["kind"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(kinds, ["captured", "confirming", "answered", "halted"]);
        assert!(stream.contains("\"allowed\":false"));
    }

    #[tokio::test]
    async fn stop_ends_a_run_that_is_waiting_for_an_answer() {
        let app = router(Scripted, Env::for_test(true));
        let id = start_ok(&app, "wait").await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        call(&app, "POST", &format!("/v1/sessions/{id}/stop"), None).await;
        wait_ended(&app, &id).await;
        let (_, body) = call(&app, "GET", &format!("/v1/sessions/{id}"), None).await;
        assert!(body.contains("stopped"), "{body}");
    }

    #[tokio::test]
    async fn a_message_reaches_a_running_session_and_is_refused_otherwise() {
        let app = router(Scripted, Env::for_test(true));
        let id = start_ok(&app, "steer").await;
        let path = format!("/v1/sessions/{id}/messages");
        let say = |t: &str| Some(json!({"text": t}));
        assert_eq!(
            call(&app, "POST", &path, say("  ")).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(&app, "POST", "/v1/sessions/nope/messages", say("x"))
                .await
                .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&app, "POST", &path, say("the other folder")).await.0,
            StatusCode::ACCEPTED
        );
        wait_ended(&app, &id).await;
        let (_, events) = call(&app, "GET", &format!("/v1/sessions/{id}/events"), None).await;
        assert!(
            events.contains("steered") && events.contains("the other folder"),
            "{events}"
        );
        assert_eq!(
            call(&app, "POST", &path, say("late")).await.0,
            StatusCode::CONFLICT
        );
    }

    #[tokio::test]
    async fn a_price_turns_usage_into_dollars_and_a_cap_needs_one() {
        let app = router(Scripted, Env::for_test(true));
        let body = |extra: Value| {
            let mut b = start_body("plain").unwrap();
            b.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            Some(b)
        };
        let (status, _) = call(&app, "POST", "/v1/sessions", body(json!({"max_cost": 0.5}))).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "a cap without a price is refused"
        );
        let price = json!({"input": 10.0, "output": 100.0});
        let id = start_ok_with(
            &app,
            body(json!({"max_cost": 0.5, "price": price})).unwrap(),
        )
        .await;
        wait_ended(&app, &id).await;
        let (_, shown) = call(&app, "GET", &format!("/v1/sessions/{id}"), None).await;
        // 100 prompt tokens at $10 per million plus 5 completion tokens at $100 per million.
        let cost = serde_json::from_str::<Value>(&shown).unwrap()["cost"]
            .as_f64()
            .unwrap();
        assert!((cost - 0.0015).abs() < 1e-9, "{shown}");
    }

    #[tokio::test]
    async fn bad_requests_and_unknown_sessions_get_clear_errors() {
        let app = router(Scripted, Env::for_test(true));
        assert_eq!(
            call(&app, "POST", "/v1/sessions", start_body("  ")).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(&app, "POST", "/v1/sessions", Some(json!({ "task": "x" })))
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            call(&app, "GET", "/v1/sessions/nope", None).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&app, "GET", "/v1/sessions/nope/steps/1", None).await.0,
            StatusCode::NOT_FOUND
        );
    }

    /// Remembers what it was asked to run, then finishes at once.
    struct Capture(Arc<Mutex<Option<RunRequest>>>);

    impl Launch for Capture {
        fn launch(&self, req: RunRequest, s: Arc<Session>) -> Job {
            *self.0.lock().unwrap() = Some(req);
            Box::pin(async move {
                s.record(&Event::Halted {
                    step: 0,
                    halt: Halt::Done("ok".into()),
                })
            })
        }
    }

    fn capture_app(env: Env) -> (Router, Arc<Mutex<Option<RunRequest>>>) {
        let seen = Arc::new(Mutex::new(None));
        (router(Capture(seen.clone()), env), seen)
    }

    #[tokio::test]
    async fn nothing_starts_until_the_privacy_notice_is_accepted() {
        let (app, seen) = capture_app(Env::for_test(false));
        let (code, body) = call(&app, "POST", "/v1/sessions", start_body("x")).await;
        assert_eq!(code, StatusCode::PRECONDITION_FAILED);
        assert!(
            body.contains("privacy_not_acknowledged") && body.contains("screenshots"),
            "{body}"
        );
        assert!(seen.lock().unwrap().is_none(), "the launcher must not run");
        let (_, shown) = call(&app, "GET", "/v1/settings", None).await;
        assert!(shown.contains("privacy_notice"), "{shown}");
        let (code, _) = call(&app, "POST", "/v1/settings/acknowledge", None).await;
        assert_eq!(code, StatusCode::NO_CONTENT);
        start_ok(&app, "x").await;
    }

    #[tokio::test]
    async fn saved_settings_fill_in_what_a_run_leaves_out_and_the_key_comes_from_the_keyring() {
        let env = Env::for_test(true);
        let path = env.settings_path.clone();
        let (app, seen) = capture_app(env);
        let put = |b: Value| call(&app, "PUT", "/v1/settings", Some(b));
        let (code, _) = put(json!({ "base_url": "http://localhost:11434/v1", "model": "llava", "no_tools": true, "api_key": "sk-top-secret" })).await;
        assert_eq!(code, StatusCode::NO_CONTENT);

        let (_, shown) = call(&app, "GET", "/v1/settings", None).await;
        assert!(
            shown.contains("llava") && shown.contains("\"has_key\":true"),
            "{shown}"
        );
        assert!(
            !shown.contains("sk-top-secret"),
            "the API never returns the key"
        );
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(
            on_disk.contains("llava") && !on_disk.contains("sk-top-secret"),
            "{on_disk}"
        );

        let id = start_ok_with(&app, json!({ "task": "t" })).await;
        let req = seen.lock().unwrap().take().unwrap();
        assert_eq!(
            (req.base_url.as_str(), req.model.as_str(), req.no_tools),
            ("http://localhost:11434/v1", "llava", true)
        );
        assert_eq!(req.api_key.as_deref(), Some("sk-top-secret"));
        assert!(!format!("{req:?}").contains("sk-top-secret"));
        wait_ended(&app, &id).await;

        // A model's profile switches its quirks on for that model only.
        let (code, _) =
            put(json!({ "profile": { "model": "qwen-vl", "relative_coords": true } })).await;
        assert_eq!(code, StatusCode::NO_CONTENT);
        let id = start_ok_with(&app, json!({ "task": "t", "model": "qwen-vl" })).await;
        let req = seen.lock().unwrap().take().unwrap();
        assert!(req.relative_coords, "profile applies to its model");
        wait_ended(&app, &id).await;
        let id = start_ok_with(&app, json!({ "task": "t" })).await;
        assert!(
            !seen.lock().unwrap().take().unwrap().relative_coords,
            "and not to others"
        );
        wait_ended(&app, &id).await;

        // A value in the request wins over the saved one; clearing the key removes it.
        start_ok_with(&app, json!({ "task": "t", "model": "other" })).await;
        assert_eq!(seen.lock().unwrap().take().unwrap().model, "other");
        let (code, _) = put(json!({ "api_key": "" })).await;
        assert_eq!(code, StatusCode::NO_CONTENT);
        let (_, shown) = call(&app, "GET", "/v1/settings", None).await;
        assert!(shown.contains("\"has_key\":false"), "{shown}");
    }

    #[tokio::test]
    async fn bad_settings_are_refused_and_not_saved() {
        let (app, _) = capture_app(Env::for_test(true));
        let (code, body) = call(
            &app,
            "PUT",
            "/v1/settings",
            Some(json!({ "base_url": "localhost:11434" })),
        )
        .await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        let (_, shown) = call(&app, "GET", "/v1/settings", None).await;
        assert!(shown.contains("\"base_url\":null"), "{shown}");
        // With no model anywhere, a run says what to do rather than failing later.
        let (code, body) = call(&app, "POST", "/v1/sessions", Some(json!({ "task": "t" }))).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("kilat settings set --model"), "{body}");
    }

    #[test]
    fn session_ids_never_repeat_even_within_a_millisecond() {
        assert_eq!(next_id(None, 7), 7);
        assert_eq!(next_id(Some(5), 7), 7);
        assert_eq!(next_id(Some(7), 7), 8, "same millisecond as the newest");
        assert_eq!(next_id(Some(9), 7), 10, "clock behind the newest");
    }

    #[tokio::test]
    async fn a_launcher_that_returns_without_a_result_does_not_wedge_the_daemon() {
        struct Quits;
        impl Launch for Quits {
            fn launch(&self, _: RunRequest, _: Arc<Session>) -> Job {
                Box::pin(async {})
            }
        }
        let app = router(Quits, Env::for_test(true));
        let id = start_ok(&app, "x").await;
        wait_ended(&app, &id).await;
        start_ok(&app, "y").await;
    }

    #[tokio::test]
    async fn serves_over_the_local_endpoint_and_refuses_a_second_daemon() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let path = std::env::temp_dir().join(format!("kilat-test-{}.sock", std::process::id()));
        let p = path.clone();
        let server = tokio::spawn(async move { serve(&p, Scripted, Env::for_test(true)).await });
        let mut stream = loop {
            if let Ok(s) = transport::connect(&path).await {
                break s;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        stream
            .write_all(b"GET /v1/status HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        assert!(
            reply.starts_with("HTTP/1.1 200") && reply.contains("\"active\":null"),
            "{reply}"
        );
        assert!(serve(&path, Scripted, Env::for_test(true))
            .await
            .unwrap_err()
            .contains("already listening"));
        server.abort();
        let _ = std::fs::remove_file(path);
    }
}
