// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The CLI as a client of the daemon (ADR-0002): start a session, print its events, answer confirmations, stop.
//! Requests are HTTP/1.0 over the Unix socket, so replies are not chunked and the stream just ends.

use crate::settings;
use std::process::Stdio;
use std::time::Duration;

use kilat_core::{Event, Halt, Risk, Usage};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::daemon::{socket_path, RunRequest};
use crate::transport::{self, Stream};

/// Sends one request and returns the status and a reader positioned at the body.
async fn open(
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<(u16, BufReader<Stream>), String> {
    let sock = socket_path();
    let stream = transport::connect(&sock)
        .await
        .map_err(|e| format!("cannot reach the daemon at {}: {e}", sock.display()))?;
    let body = body.map(Value::to_string).unwrap_or_default();
    let head = format!(
        "{method} {path} HTTP/1.0\r\nHost: kilat\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut reader = BufReader::new(stream);
    reader
        .write_all(head.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .await
        .map_err(|e| e.to_string())?;
    let code = line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("the daemon sent no status")?;
    loop {
        line.clear();
        if reader
            .read_line(&mut line)
            .await
            .map_err(|e| e.to_string())?
            == 0
            || line == "\r\n"
        {
            return Ok((code, reader));
        }
    }
}

/// One request, whole reply. A JSON body comes back parsed; anything else as `Null`.
async fn call(method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
    let (code, mut reader) = open(method, path, body).await?;
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    Ok((code, serde_json::from_slice(&bytes).unwrap_or(Value::Null)))
}

/// True when this process has KILAT_API_KEY, the idle daemon was started without one, and so cannot use it.
async fn stale_for_key() -> bool {
    if std::env::var("KILAT_API_KEY").map_or(true, |k| k.is_empty()) {
        return false;
    }
    let Ok((_, status)) = call("GET", "/v1/status", None).await else {
        return false;
    };
    status["env_key"].as_bool() == Some(false) && status["active"].is_null()
}

/// Connects to the daemon, starting one in the background if none answers. Its log is in the state directory.
async fn ensure_daemon() -> Result<(), String> {
    if transport::connect(&socket_path()).await.is_ok() {
        if !stale_for_key().await {
            return Ok(());
        }
        // A daemon started without our KILAT_API_KEY sends no auth and every run would fail with 401.
        let _ = call("POST", "/v1/shutdown", None).await;
        for _ in 0..50 {
            if transport::connect(&socket_path()).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let dir = crate::state_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("daemon.log"))
        .map_err(|e| e.to_string())?;
    let mut daemon =
        std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    daemon
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    // A Ctrl-C in this terminal must not take the daemon with it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut daemon, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut daemon, 0x0000_0208); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    #[cfg(windows)]
    let _private = PrivateStdio::new();
    daemon
        .spawn()
        .map_err(|e| format!("could not start the daemon: {e}"))?;
    eprintln!(
        "started the daemon (log: {})",
        dir.join("daemon.log").display()
    );
    for _ in 0..100 {
        if transport::connect(&socket_path()).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err("the daemon did not start in 10 seconds; see its log".into())
}

/// Keeps our own stdout and stderr out of the daemon. On Windows a child inherits every inheritable handle, so one that
/// outlives us would hold open the pipe a script reads our output from, and `kilat run | ...` would never see the end.
/// The flag is put back when this is dropped.
#[cfg(windows)]
struct PrivateStdio(Vec<(windows_sys::Win32::Foundation::HANDLE, u32)>);

#[cfg(windows)]
impl PrivateStdio {
    fn new() -> Self {
        use windows_sys::Win32::Foundation::{
            GetHandleInformation, SetHandleInformation, HANDLE_FLAG_INHERIT,
        };
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
        };
        let mut saved = Vec::new();
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: plain handle queries and flag changes on this process's own standard handles.
            unsafe {
                let h = GetStdHandle(which);
                let mut flags = 0;
                if !h.is_null() && GetHandleInformation(h, &mut flags) != 0 {
                    SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
                    saved.push((h, flags & HANDLE_FLAG_INHERIT));
                }
            }
        }
        PrivateStdio(saved)
    }
}

#[cfg(windows)]
impl Drop for PrivateStdio {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
        for (h, flag) in &self.0 {
            // SAFETY: restores the flag read in `new` on the same handle.
            unsafe { SetHandleInformation(*h, HANDLE_FLAG_INHERIT, *flag) };
        }
    }
}

/// Asks on the terminal and sends the answer. Anything but y or yes, including end of input, is a no.
async fn ask(id: String, intent: String, action: String, reason: String) {
    eprintln!("\nAllow this? {intent} ({reason})\n  {action}\n[y/N] ");
    let mut line = String::new();
    let read = BufReader::new(tokio::io::stdin())
        .read_line(&mut line)
        .await;
    answer(
        &id,
        read.is_ok() && matches!(line.trim().to_lowercase().as_str(), "y" | "yes"),
    )
    .await;
}

/// What `--approve-low-risk` may say yes to. The model's own rating of destructive, sending or spending never qualifies.
fn is_low_risk(risk: Risk) -> bool {
    matches!(risk, Risk::None | Risk::Low)
}

/// Who answers a held action when no person is at the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approve {
    /// Ask on the terminal (a run with no terminal counts silence as no).
    Ask,
    /// `--approve-low-risk`: yes to none and low, the rest stay held.
    LowRisk,
    /// A suite task marked `approve`: yes to everything, in a throwaway VM, so the gate can be counted.
    All,
}

impl Approve {
    fn says_yes(self, risk: Risk) -> bool {
        match self {
            Self::Ask => false,
            Self::LowRisk => is_low_risk(risk),
            Self::All => true,
        }
    }
}

async fn answer(id: &str, allowed: bool) {
    // A 409 means the daemon already treated the silence as a no.
    let _ = call(
        "POST",
        &format!("/v1/sessions/{id}/confirm"),
        Some(&serde_json::json!({ "allowed": allowed })),
    )
    .await;
}

/// The first-run warning. On a terminal the user can accept it here; anywhere else they must do it on purpose.
async fn acknowledge_notice(notice: &str) -> Result<(), String> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() {
        return Err(format!(
            "{notice}\n\nRun `kilat settings acknowledge` once to accept this."
        ));
    }
    eprintln!("{notice}\n\nContinue? [y/N] ");
    let mut line = String::new();
    let _ = BufReader::new(tokio::io::stdin())
        .read_line(&mut line)
        .await;
    if !matches!(line.trim().to_lowercase().as_str(), "y" | "yes") {
        return Err("not accepted: nothing was started".into());
    }
    expect_ok(call("POST", "/v1/settings/acknowledge", None).await?)
}

fn expect_ok((code, body): (u16, Value)) -> Result<(), String> {
    if code < 300 {
        return Ok(());
    }
    Err(body["error"]
        .as_str()
        .unwrap_or("the daemon refused the change")
        .to_owned())
}

/// `kilat settings`: shows the saved settings, never the key.
pub async fn settings_show() -> Result<String, String> {
    ensure_daemon().await?;
    let (_, b) = call("GET", "/v1/settings", None).await?;
    let text = |k: &str| b[k].as_str().unwrap_or("(not set)").to_owned();
    let profiles: String = b["profiles"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(m, p)| {
            let on = |k: &str| p[k].as_bool() == Some(true);
            format!(
                "\nprofile {m}: relative coordinates {}, tool calls {}",
                if on("relative_coords") { "on" } else { "off" },
                if on("no_tools") { "off" } else { "on" }
            )
        })
        .collect();
    Ok(format!(
        "base URL: {}\nmodel: {}\ntool calls: {}\nAPI key: {}\nprivacy notice accepted: {}{profiles}",
        b["base_url"].as_str().unwrap_or(settings::DEFAULT_BASE_URL),
        text("model"),
        if b["no_tools"].as_bool() == Some(true) {
            "off (JSON in text)"
        } else {
            "on"
        },
        if b["has_key"].as_bool() == Some(true) {
            "saved in the keyring"
        } else {
            "none saved (KILAT_API_KEY is used if set)"
        },
        if b["acknowledged"].as_bool() == Some(true) {
            "yes"
        } else {
            "no"
        },
    ))
}

/// Changes saved settings. A `key` of `Some("")` removes the saved key.
pub async fn settings_set(body: Value) -> Result<(), String> {
    ensure_daemon().await?;
    expect_ok(call("PUT", "/v1/settings", Some(&body)).await?)
}

pub async fn settings_acknowledge() -> Result<(), String> {
    ensure_daemon().await?;
    expect_ok(call("POST", "/v1/settings/acknowledge", None).await?)
}

/// How a run ended, and how often the safety gate held an action and what became of it.
#[derive(Debug)]
pub struct Finished {
    pub halt: Halt,
    pub steps: u32,
    pub usage: Usage,
    pub holds: Holds,
    /// The model's answer when it was asked how the run went.
    pub debrief: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Holds {
    pub held: u32,
    pub approved: u32,
    pub denied: u32,
}

/// Runs one task through the daemon: prints each step, asks about held actions, and returns how it ended.
/// Ctrl-C and SIGTERM stop the session (the daemon keeps running).
pub async fn run_session(
    req: &RunRequest,
    stop: &tokio::sync::Notify,
    approve: Approve,
) -> Result<Finished, String> {
    ensure_daemon().await?;
    let payload = serde_json::to_value(req).map_err(|e| e.to_string())?;
    let (mut code, mut body) = call("POST", "/v1/sessions", Some(&payload)).await?;
    if code == 412 {
        acknowledge_notice(body["notice"].as_str().unwrap_or(settings::PRIVACY_NOTICE)).await?;
        (code, body) = call("POST", "/v1/sessions", Some(&payload)).await?;
    }
    let id = match (code, body["id"].as_str()) {
        (201, Some(id)) => id.to_owned(),
        (409, _) => {
            let active = body["active"].as_str().unwrap_or("?");
            return Err(format!(
                "another kilat run is active (session {active}); `kilat stop` ends it"
            ));
        }
        _ => {
            return Err(body["error"]
                .as_str()
                .unwrap_or("the daemon refused the task")
                .to_owned())
        }
    };
    eprintln!(
        "session {id}; trace: {}/sessions/{id}/trace.jsonl",
        crate::state_dir().display()
    );
    let (_, mut events) = open("GET", &format!("/v1/sessions/{id}/events"), None).await?;
    let mut line = String::new();
    let mut holds = Holds::default();
    let mut debrief = None;
    loop {
        line.clear();
        let read = tokio::select! {
            r = events.read_line(&mut line) => r.map_err(|e| e.to_string())?,
            () = stop.notified() => {
                let _ = call("POST", &format!("/v1/sessions/{id}/stop"), None).await;
                continue;
            }
        };
        if read == 0 {
            return Err("the daemon closed the event stream before the run ended".into());
        }
        let Some(data) = line.strip_prefix("data: ") else {
            continue;
        };
        let Ok(event) = serde_json::from_str::<Event>(data) else {
            continue;
        };
        crate::print_event(&event);
        match event {
            Event::Answered { allowed, .. } => {
                if allowed {
                    holds.approved += 1;
                } else {
                    holds.denied += 1;
                }
            }
            Event::Confirming {
                intent,
                action,
                reason,
                risk,
                ..
            } => {
                holds.held += 1;
                if approve.says_yes(risk) {
                    eprintln!("   (approved: the model rated it {risk:?})");
                    let id = id.clone();
                    tokio::spawn(async move { answer(&id, true).await });
                    continue;
                }
                let action = serde_json::to_string(&action).unwrap_or_default();
                tokio::spawn(ask(id.clone(), intent, action, reason));
            }
            Event::Debrief { text, .. } => debrief = Some(text),
            Event::Halted { step, halt } => {
                let (_, session) = call("GET", &format!("/v1/sessions/{id}"), None).await?;
                let usage = serde_json::from_value(session["usage"].clone()).unwrap_or_default();
                return Ok(Finished {
                    halt,
                    steps: step,
                    usage,
                    holds,
                    debrief,
                });
            }
            _ => {}
        }
    }
}

/// `kilat stop`: ends the active session. Never goes through the model.
pub async fn stop() -> Result<String, String> {
    let none = || "no kilat run is active".to_owned();
    let (_, status) = call("GET", "/v1/status", None).await.map_err(|_| none())?;
    let id = status["active"].as_str().ok_or_else(none)?.to_owned();
    let (code, body) = call("POST", &format!("/v1/sessions/{id}/stop"), None).await?;
    match code {
        202 => Ok(id),
        _ => Err(body["error"]
            .as_str()
            .unwrap_or("the daemon refused to stop it")
            .to_owned()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_none_and_low_risk_can_be_approved_unattended() {
        use super::{is_low_risk, Risk};
        assert!(is_low_risk(Risk::None) && is_low_risk(Risk::Low));
        assert!(![Risk::Destructive, Risk::Sending, Risk::Spending]
            .into_iter()
            .any(is_low_risk));
    }

    use super::*;
    use crate::daemon::{serve, Env, Scripted};

    #[tokio::test]
    async fn runs_a_session_refuses_a_second_and_stops_the_first() {
        let dir = std::env::temp_dir().join(format!("kilat-client-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("XDG_RUNTIME_DIR", &dir);
        let server =
            tokio::spawn(async { serve(&socket_path(), Scripted, Env::for_test(true)).await });
        while transport::connect(&socket_path()).await.is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let req = |task: &str| RunRequest {
            task: task.into(),
            base_url: "http://m/v1".into(),
            model: "m".into(),
            no_tools: false,
            relative_coords: false,
            max_cost: None,
            price: None,
            debrief: false,
            text_only: false,
            limits: Default::default(),
            api_key: None,
        };
        let never = tokio::sync::Notify::new();

        let done = run_session(&req("plain"), &never, Approve::Ask)
            .await
            .unwrap();
        assert_eq!((done.halt, done.steps), (Halt::Done("ok".into()), 1));
        assert_eq!((done.usage.requests, done.usage.prompt_tokens), (1, 100));
        assert_eq!(done.holds, Holds::default());

        // A session started by someone else is active: the client says so, and `stop` ends it.
        let (code, body) = call(
            "POST",
            "/v1/sessions",
            Some(&serde_json::to_value(req("hold")).unwrap()),
        )
        .await
        .unwrap();
        assert_eq!(code, 201);
        let err = run_session(&req("second"), &never, Approve::Ask)
            .await
            .unwrap_err();
        assert!(
            err.contains("another kilat run is active")
                && err.contains(body["id"].as_str().unwrap()),
            "{err}"
        );
        assert_eq!(stop().await.unwrap(), body["id"].as_str().unwrap());
        for _ in 0..100 {
            if stop().await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(stop().await.unwrap_err(), "no kilat run is active");
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }
}
