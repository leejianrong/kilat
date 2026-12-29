// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The local daemon (ADR-0002): the agent loop behind one `/v1` API on a Unix socket, with one active session.
//! The CLI and the UI are clients of this API. Nothing listens on a network port.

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

/// The body of `POST /v1/sessions`. The API key is never part of it: the daemon reads `KILAT_API_KEY`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRequest {
    pub task: String,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub no_tools: bool,
    #[serde(flatten)]
    pub limits: Limits,
}

impl RunRequest {
    pub fn config(&self) -> OpenAiConfig {
        OpenAiConfig {
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            api_key: std::env::var("KILAT_API_KEY").ok(),
            tool_calls: !self.no_tools,
            timeout: Duration::from_secs(60),
        }
    }

    pub fn budget(&self) -> Budget {
        Budget {
            max_steps: self.limits.max_steps,
            max_time: Duration::from_secs(self.limits.max_time),
            confirm_timeout: Duration::from_secs(self.limits.confirm_timeout),
            max_actions_per_sec: self.limits.max_actions_per_sec,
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
}

impl Session {
    fn new(id: String, task: String) -> Arc<Session> {
        Arc::new(Session {
            id,
            task,
            events: Mutex::new(Vec::new()),
            tick: watch::channel(0).0,
            ended: AtomicBool::new(false),
            stop: Notify::new(),
            pending: Mutex::new(None),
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

struct App {
    launcher: Box<dyn Launch>,
    active: Mutex<Option<Arc<Session>>>,
    sessions: Mutex<Vec<Arc<Session>>>,
}

type Shared = Arc<App>;

pub fn router(launcher: impl Launch) -> Router {
    let app: Shared = Arc::new(App {
        launcher: Box::new(launcher),
        active: Mutex::new(None),
        sessions: Mutex::new(Vec::new()),
    });
    Router::new()
        .route("/v1/status", get(status))
        .route("/v1/sessions", post(start))
        .route("/v1/sessions/{id}", get(show))
        .route("/v1/sessions/{id}/events", get(events))
        .route("/v1/sessions/{id}/steps/{n}", get(screenshot))
        .route("/v1/sessions/{id}/confirm", post(confirm))
        .route("/v1/sessions/{id}/stop", post(stop))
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
    Json(json!({ "version": env!("CARGO_PKG_VERSION"), "active": active_id(&app) }))
}

async fn start(State(app): State<Shared>, Json(req): Json<RunRequest>) -> Response {
    if req.task.trim().is_empty() {
        return error(StatusCode::BAD_REQUEST, "the task is empty");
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
        let s = Session::new(id.to_string(), req.task.clone());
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
        "events": log.len(), "halt": halt,
    });
    Json(body).into_response()
}

/// Server-sent events: every event of the session from the start, then live ones, ending after the final one.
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

/// Listens on `path` (mode 0600) until SIGTERM or Ctrl-C. Refuses to start if another daemon answers there.
pub async fn serve(path: &Path, launcher: impl Launch) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::{UnixListener, UnixStream};
    use tokio::signal::unix::{signal, SignalKind};

    if path.exists() {
        if UnixStream::connect(path).await.is_ok() {
            return Err(format!(
                "a daemon is already listening on {}",
                path.display()
            ));
        }
        let _ = std::fs::remove_file(path);
    }
    std::fs::create_dir_all(path.parent().unwrap_or(path)).map_err(|e| e.to_string())?;
    let listener = UnixListener::bind(path).map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut int = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    eprintln!("kilat daemon listening on {}", path.display());
    let served = tokio::select! {
        r = axum::serve(listener, router(launcher)) => r.map_err(|e| e.to_string()),
        _ = term.recv() => Ok(()),
        _ = int.recv() => Ok(()),
    };
    let _ = std::fs::remove_file(path);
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
            if req.task == "plain" {
                s.record(&Event::Halted {
                    step: 1,
                    halt: Halt::Done("ok".into()),
                });
                return;
            }
            let proposal = Proposal {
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
        let (code, body) = call(app, "POST", "/v1/sessions", start_body(task)).await;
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
    async fn a_second_start_is_rejected_with_the_active_id_until_the_first_ends() {
        let app = router(Scripted);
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
        let app = router(Scripted);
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
        let app = router(Scripted);
        let id = start_ok(&app, "wait").await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        call(&app, "POST", &format!("/v1/sessions/{id}/stop"), None).await;
        wait_ended(&app, &id).await;
        let (_, body) = call(&app, "GET", &format!("/v1/sessions/{id}"), None).await;
        assert!(body.contains("stopped"), "{body}");
    }

    #[tokio::test]
    async fn bad_requests_and_unknown_sessions_get_clear_errors() {
        let app = router(Scripted);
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
        let app = router(Quits);
        let id = start_ok(&app, "x").await;
        wait_ended(&app, &id).await;
        start_ok(&app, "y").await;
    }

    #[tokio::test]
    async fn serves_over_a_unix_socket_and_refuses_a_second_daemon() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let path = std::env::temp_dir().join(format!("kilat-test-{}.sock", std::process::id()));
        let p = path.clone();
        let server = tokio::spawn(async move { serve(&p, Scripted).await });
        let mut stream = loop {
            if let Ok(s) = tokio::net::UnixStream::connect(&path).await {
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
        assert!(serve(&path, Scripted)
            .await
            .unwrap_err()
            .contains("already listening"));
        server.abort();
        let _ = std::fs::remove_file(path);
    }
}
