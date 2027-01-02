// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! `kilat dash`: a local page to watch a run as it happens, replay finished ones and compare versions.
//! It only reads the run folders (`<root>/haiku/*` and `<root>/runs/*`, each with `sessions/<id>/trace.jsonl`,
//! `step-N.jpg` and, once a run ends, `results.json`). The page polls; a session is live until it has a `halted` line.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use axum::extract::{Path as UrlPath, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

const KINDS: [&str; 2] = ["haiku", "runs"];
/// A trace nobody has written to for this long and with no `halted` line is a run that was cut off.
const STALE: Duration = Duration::from_secs(120);

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// `About N% of the screen changed ...` or `The screen did not visibly change` in an observation.
fn change(observation: &str) -> Option<u32> {
    if observation.contains("did not visibly change") {
        return Some(0);
    }
    let rest = observation.split("About ").nth(1)?;
    rest.split('%').next()?.trim().parse().ok()
}

/// One step per `decided` line, with what came before (verdict, the diff line) and after (held, invalid) it.
fn steps(trace: &str) -> Value {
    let mut out: Vec<Value> = Vec::new();
    let mut pending = json!({});
    for ev in trace
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        let n = ev["step"].as_u64().unwrap_or(0);
        match text(&ev, "kind") {
            "prompted" if text(&ev, "call") == "decide" => {
                let t = text(&ev, "text");
                pending["input"] = t.into();
                pending["change"] = change(t).map_or(Value::Null, Value::from);
                pending["nudge"] = t.contains("same action three times").into();
            }
            "decided" => {
                let raw = text(&ev, "raw");
                let mut a: Value = serde_json::from_str(raw).unwrap_or(json!({}));
                let then = a["then"].as_array().map_or(0, Vec::len);
                let plan = a["plan"].clone();
                let (intent, risk, act) =
                    (a["intent"].clone(), a["risk"].clone(), a["action"].clone());
                if let Some(o) = a.as_object_mut() {
                    for k in ["intent", "risk", "action", "plan", "then"] {
                        o.remove(k);
                    }
                }
                let mut s = json!({
                    "n": n, "t": ev["t"], "raw": raw, "reasoning": ev["reasoning"],
                    "ptok": ev["prompt_tokens"], "ctok": ev["completion_tokens"],
                    "intent": intent, "risk": risk, "act": act, "args": a, "then": then, "plan": plan,
                });
                s.as_object_mut()
                    .unwrap()
                    .extend(pending.as_object().cloned().unwrap_or_default());
                pending = json!({});
                out.push(s);
            }
            "perceived" => {
                let ms = ev["raw"]["ocr_ms"].as_u64().unwrap_or(0)
                    + ev["raw"]["detect_ms"].as_u64().unwrap_or(0)
                    + ev["raw"]["tree_ms"].as_u64().unwrap_or(0);
                pending["seen"] =
                    json!({"elements": ev["elements"].as_array().map_or(0, Vec::len), "ms": ms});
            }
            kind @ ("verified" | "confirming" | "answered" | "invalid") => {
                if let Some(s) = out.iter_mut().rev().find(|s| s["n"] == n) {
                    let note = match kind {
                        "verified" => json!({"verdict": text(&ev, "verdict")}),
                        "confirming" => json!({"held": text(&ev, "reason")}),
                        "answered" => json!({"allowed": ev["allowed"]}),
                        _ => json!({"invalid": text(&ev, "problem")}),
                    };
                    s.as_object_mut()
                        .unwrap()
                        .extend(note.as_object().cloned().unwrap());
                }
            }
            _ => {}
        }
    }
    Value::Array(out)
}

fn modified(p: &Path) -> Option<SystemTime> {
    p.metadata().and_then(|m| m.modified()).ok()
}

/// What the run list shows for one session.
fn summary(dir: &Path) -> Option<Value> {
    let trace = std::fs::read_to_string(dir.join("trace.jsonl")).ok()?;
    let lines: Vec<Value> = trace
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let head = lines.iter().find(|l| l.get("task").is_some())?;
    let halt = lines
        .iter()
        .find(|l| text(l, "kind") == "halted")
        .map(|l| l["halt"].clone());
    let last_t = lines
        .iter()
        .filter_map(|l| l["t"].as_u64())
        .max()
        .unwrap_or(0);
    let fresh = modified(&dir.join("trace.jsonl"))
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|e| e < STALE);
    Some(json!({
        "id": dir.file_name()?.to_str()?, "task": head["task"], "model": head["model"],
        "version": head.get("version").cloned().unwrap_or_else(|| "before stamp".into()),
        "started_ms": head["started_ms"].as_u64().or_else(|| head["started_ms"].as_str()?.parse().ok()),
        "steps": lines.iter().filter(|l| text(l, "kind") == "decided").count(),
        "seconds": last_t / 1000, "halt": halt, "live": halt.is_none() && fresh,
    }))
}

/// Sessions of one run folder, oldest first, joined to `results.json` when it has one row per session.
fn sessions(run: &Path) -> Vec<Value> {
    let mut dirs: Vec<(u64, PathBuf)> = std::fs::read_dir(run.join("sessions"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
        .collect();
    dirs.sort();
    let mut list: Vec<Value> = dirs.iter().filter_map(|(_, d)| summary(d)).collect();
    let results: Vec<Value> = std::fs::read_to_string(run.join("results.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["runs"].as_array().cloned())
        .into_iter()
        .flatten()
        .flat_map(|pass| pass.as_array().cloned().unwrap_or_default())
        .collect();
    if results.len() == list.len() {
        for (s, r) in list.iter_mut().zip(results) {
            let o = s.as_object_mut().unwrap();
            o.insert("task_id".into(), r["id"].clone());
            o.insert("class".into(), r["class"].clone());
            o.insert("passed".into(), r["passed"].clone());
            o.insert("check".into(), r["check"].clone());
        }
    }
    list
}

async fn runs(State(root): State<PathBuf>) -> Json<Value> {
    let mut all = Vec::new();
    for kind in KINDS {
        let mut names: Vec<_> = std::fs::read_dir(root.join(kind))
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        names.sort();
        for name in names.into_iter().rev().take(60) {
            let s = sessions(&root.join(kind).join(&name));
            if !s.is_empty() {
                all.push(json!({"kind": kind, "name": name, "sessions": s}));
            }
        }
    }
    Json(json!(all))
}

/// `..` or a path separator in a URL part would leave the run folders.
fn plain(parts: &[&str]) -> bool {
    parts
        .iter()
        .all(|p| !p.is_empty() && !p.contains(['/', '\\']) && *p != "..")
}

fn session_dir(root: &Path, kind: &str, run: &str, sid: &str) -> Option<PathBuf> {
    (KINDS.contains(&kind) && plain(&[run, sid]))
        .then(|| root.join(kind).join(run).join("sessions").join(sid))
}

async fn session(
    State(root): State<PathBuf>,
    UrlPath((kind, run, sid)): UrlPath<(String, String, String)>,
) -> Response {
    let trace = session_dir(&root, &kind, &run, &sid)
        .and_then(|d| std::fs::read_to_string(d.join("trace.jsonl")).ok());
    match trace {
        Some(t) => Json(steps(&t)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// What perception found on one step: the `perceived` event, or 404 for a run made before it was recorded or with an image model.
async fn perceived(
    State(root): State<PathBuf>,
    UrlPath((kind, run, sid, n)): UrlPath<(String, String, String, u64)>,
) -> Response {
    let found = session_dir(&root, &kind, &run, &sid)
        .and_then(|d| std::fs::read_to_string(d.join("trace.jsonl")).ok())
        .and_then(|t| {
            t.lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .find(|e| text(e, "kind") == "perceived" && e["step"].as_u64() == Some(n))
        });
    match found {
        Some(e) => Json(e).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn frame(
    State(root): State<PathBuf>,
    UrlPath((kind, run, sid, n)): UrlPath<(String, String, String, u32)>,
) -> Response {
    let jpg = session_dir(&root, &kind, &run, &sid)
        .and_then(|d| std::fs::read(d.join(format!("step-{n}.jpg"))).ok());
    match jpg {
        Some(b) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "max-age=3600"),
            ],
            b,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub fn router(root: PathBuf) -> Router {
    Router::new()
        .route("/", get(|| async { Html(include_str!("dash.html")) }))
        .route("/api/runs", get(runs))
        .route("/api/session/{kind}/{run}/{sid}", get(session))
        .route("/api/perceived/{kind}/{run}/{sid}/{n}", get(perceived))
        .route("/frame/{kind}/{run}/{sid}/{n}", get(frame))
        .with_state(root)
}

pub async fn serve(root: PathBuf, port: u16) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| format!("port {port}: {e}"))?;
    println!(
        "kilat dash: http://127.0.0.1:{port}  (runs in {})",
        root.display()
    );
    axum::serve(listener, router(root))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    const TRACE: &str = r#"{"base_url":"http://m/v1","model":"semula","started_ms":"5","task":"add","version":"v0.1.0-alpha.2"}
{"kind":"captured","step":1,"t":10}
{"kind":"perceived","step":1,"elements":[{"id":1,"role":"button","name":"Open","state":"","region":"","bounds":[0,0,50,50]}],"raw":{"ocr":[{"text":"Open","score":0.99,"bounds":[5,5,40,20]}],"detector":[{"text":"","score":0.8,"bounds":[0,0,50,50]}],"ocr_ms":700,"detect_ms":500}}
{"kind":"prompted","step":1,"call":"decide","text":"Task: add"}
{"kind":"decided","step":1,"t":900,"prompt_tokens":1000,"completion_tokens":50,"reasoning":"think","raw":"{\"action\":\"click\",\"x\":3,\"y\":4,\"intent\":\"open\",\"risk\":\"none\",\"then\":[{\"action\":\"wait\"}]}"}
{"kind":"verified","step":1,"verdict":"allow"}
{"kind":"prompted","step":2,"call":"decide","text":"About 12% of the screen changed after your last action, within (1, 2) to (3, 4)."}
{"kind":"decided","step":2,"t":1800,"prompt_tokens":1100,"completion_tokens":40,"raw":"{\"action\":\"done\",\"intent\":\"finish\",\"risk\":\"none\"}"}
{"kind":"halted","step":2,"halt":{"halt":"done"}}
"#;

    #[test]
    fn a_step_carries_its_diff_line_verdict_batch_and_tokens() {
        let s = steps(TRACE);
        assert_eq!(s.as_array().unwrap().len(), 2);
        assert_eq!(
            (
                s[0]["act"].as_str(),
                s[0]["then"].as_u64(),
                s[0]["verdict"].as_str()
            ),
            (Some("click"), Some(1), Some("allow"))
        );
        assert_eq!(s[0]["args"], json!({"x": 3, "y": 4}));
        assert_eq!(s[0]["seen"], json!({"elements": 1, "ms": 1200}));
        assert_eq!(
            (s[1]["change"].as_u64(), s[1]["ptok"].as_u64()),
            (Some(12), Some(1100))
        );
        assert!(s[0]["change"].is_null());
    }

    #[test]
    fn a_failed_check_reaches_the_run_list() {
        let root = std::env::temp_dir().join(format!("kilat-dash-chk-{}", std::process::id()));
        let dir = root.join("sessions/7");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("trace.jsonl"), TRACE).unwrap();
        std::fs::write(
            root.join("results.json"),
            r#"{"runs":[[{"id":"h1","class":"step cap","passed":false,"check":"no sales.xlsx in Documents"}]]}"#,
        )
        .unwrap();
        let list = sessions(&root);
        assert_eq!(list[0]["check"], "no sales.xlsx in Documents");
        assert_eq!(list[0]["passed"], false);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_session_is_live_until_it_halts() {
        let root = std::env::temp_dir().join(format!("kilat-dash-{}", std::process::id()));
        let dir = root.join("haiku/r1/sessions/7");
        std::fs::create_dir_all(&dir).unwrap();
        let running: String = TRACE.lines().take(4).map(|l| format!("{l}\n")).collect();
        std::fs::write(dir.join("trace.jsonl"), running).unwrap();
        assert_eq!(summary(&dir).unwrap()["live"], true);
        std::fs::write(dir.join("trace.jsonl"), TRACE).unwrap();
        let s = summary(&dir).unwrap();
        assert_eq!(
            (s["live"].clone(), s["steps"].clone(), s["version"].clone()),
            (json!(false), json!(2), json!("v0.1.0-alpha.2"))
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn the_server_lists_runs_and_refuses_paths_outside_them() {
        let root = std::env::temp_dir().join(format!("kilat-dash-srv-{}", std::process::id()));
        let dir = root.join("runs/r1/sessions/7");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("trace.jsonl"), TRACE).unwrap();
        std::fs::write(dir.join("step-1.jpg"), b"jpg").unwrap();
        std::fs::write(root.join("secret"), "x").unwrap();
        let get = |uri: &str| {
            let app = router(root.clone());
            let req = Request::get(uri.to_owned()).body(Body::empty()).unwrap();
            async move { app.oneshot(req).await.unwrap().status() }
        };
        assert_eq!(get("/api/runs").await, StatusCode::OK);
        assert_eq!(get("/api/session/runs/r1/7").await, StatusCode::OK);
        assert_eq!(get("/frame/runs/r1/7/1").await, StatusCode::OK);
        assert_eq!(get("/frame/runs/r1/7/9").await, StatusCode::NOT_FOUND);
        assert_eq!(get("/api/perceived/runs/r1/7/1").await, StatusCode::OK);
        assert_eq!(
            get("/api/perceived/runs/r1/7/2").await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(get("/api/session/runs/../7").await, StatusCode::NOT_FOUND);
        assert_eq!(get("/api/session/etc/r1/7").await, StatusCode::NOT_FOUND);
        std::fs::remove_dir_all(root).unwrap();
    }
}
