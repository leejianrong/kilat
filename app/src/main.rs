// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The desktop shell (ADR-0002): a window and a tray icon over the daemon's local API. It holds no agent logic. The page
//! calls `api` for any endpoint, `image` for a step's screenshot and `watch` for the live event stream.

mod fence;
mod status;
mod window;

use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

/// Pressed anywhere, it stops the active session.
const STOP_KEY: &str = "ctrl+alt+Escape";

fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("kilat.sock")
}

/// Sends one HTTP/1.0 request and returns the status with a reader at the start of the body.
pub(crate) async fn open(
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<(u16, BufReader<UnixStream>), String> {
    let stream = UnixStream::connect(socket_path())
        .await
        .map_err(|e| format!("cannot reach the daemon: {e}"))?;
    let body = body.unwrap_or_default();
    let mut reader = BufReader::new(stream);
    reader
        .write_all(
            format!(
                "{method} {path} HTTP/1.0\r\nHost: kilat\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .await
        .map_err(|e| e.to_string())?;
    let status = line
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
            return Ok((status, reader));
        }
    }
}

/// Starts `kilat daemon` if nothing answers on the socket. `KILAT_BIN` overrides where the binary is looked for.
async fn ensure_daemon() -> Result<(), String> {
    if UnixStream::connect(socket_path()).await.is_ok() {
        return Ok(());
    }
    let bin = std::env::var_os("KILAT_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let beside = std::env::current_exe()
                .ok()
                .and_then(|e| Some(e.parent()?.join("kilat")));
            beside
                .filter(|p| p.exists())
                .unwrap_or_else(|| "kilat".into())
        });
    let mut daemon = std::process::Command::new(&bin);
    daemon
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut daemon, 0);
    daemon
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", bin.display()))?;
    for _ in 0..100 {
        if UnixStream::connect(socket_path()).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err("the daemon did not start in 10 seconds".into())
}

#[derive(Serialize)]
struct Reply {
    status: u16,
    body: String,
}

#[tauri::command]
async fn api(method: String, path: String, body: Option<String>) -> Result<Reply, String> {
    ensure_daemon().await?;
    let (status, mut reader) = open(&method, &path, body.as_deref()).await?;
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    Ok(Reply {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// The screenshot the model saw at `step`, as a data URL.
#[tauri::command]
async fn image(id: String, step: u32) -> Result<String, String> {
    let (status, mut reader) =
        open("GET", &format!("/v1/sessions/{id}/steps/{step}"), None).await?;
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("no screenshot for step {step}"));
    }
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Forwards each event of the session to the page as a `kilat-event` carrying the JSON text.
#[tauri::command]
async fn watch(app: AppHandle, id: String) -> Result<(), String> {
    let (_, mut reader) = open("GET", &format!("/v1/sessions/{id}/events"), None).await?;
    tauri::async_runtime::spawn(async move {
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if let Some(json) = line.strip_prefix("data:") {
                        let kind = serde_json::from_str::<serde_json::Value>(json)
                            .ok()
                            .and_then(|v| v["kind"].as_str().map(str::to_owned));
                        if let Some(st) = kind.as_deref().and_then(status::Status::after) {
                            status::show(&app, st);
                        }
                        let _ = app.emit("kilat-event", json.trim().to_owned());
                    }
                }
            }
        }
    });
    Ok(())
}

/// Stops whatever session is active; the tray's Stop item.
async fn stop_active() {
    let Ok((_, mut r)) = open("GET", "/v1/status", None).await else {
        return;
    };
    let mut bytes = Vec::new();
    let _ = r.read_to_end(&mut bytes).await;
    let id = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v["active"].as_str().map(str::to_owned));
    if let Some(id) = id {
        let _ = open("POST", &format!("/v1/sessions/{id}/stop"), None).await;
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|_, _, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        tauri::async_runtime::spawn(stop_active());
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            api,
            image,
            watch,
            window::window_state,
            window::set_mode,
            window::set_pin
        ])
        .setup(|app| {
            fence::watch(app.handle().clone());
            window::restore(&app.get_webview_window("main").expect("main window"));
            let menu = Menu::with_items(
                app,
                &[
                    &MenuItem::with_id(app, "show", "Show Kilat", true, None::<&str>)?,
                    &MenuItem::with_id(app, "stop", "Stop the task", true, None::<&str>)?,
                    &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
                ],
            )?;
            TrayIconBuilder::with_id("kilat")
                .icon(app.default_window_icon().expect("window icon").clone())
                .tooltip("Kilat")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "stop" => {
                        tauri::async_runtime::spawn(stop_active());
                    }
                    _ => app.exit(0),
                })
                .build(app)?;
            // Stops the run from any focused app. Not every desktop allows a global key (Wayland does not): then
            // the tray's Stop and the window's button remain.
            if let Err(e) = app.global_shortcut().register(STOP_KEY) {
                eprintln!("no global stop key ({STOP_KEY}): {e}");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the Kilat app");
}
