// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Keeps the window out of the agent's way (see `crates/cli/src/fence.rs`). Where the OS can exclude a window from screen
//! capture (Windows, macOS) it does, once, at startup, and the window only stops taking mouse input while an action runs.
//! Elsewhere it also hides for the instant of a capture or an action.

use std::time::Duration;

use tauri::{AppHandle, Manager};
use tokio::io::AsyncBufReadExt;

use crate::open;

/// True where `set_content_protected` removes the window from screenshots.
pub const EXCLUDED_BY_OS: bool = cfg!(any(windows, target_os = "macos"));

pub fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let _ = listen(&app).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

async fn listen(app: &AppHandle) -> Result<(), String> {
    let (_, mut reader) = open("GET", "/v1/fence", None).await?;
    let (mut line, mut hid) = (String::new(), false);
    loop {
        line.clear();
        if reader
            .read_line(&mut line)
            .await
            .map_err(|e| e.to_string())?
            == 0
        {
            return Ok(());
        }
        let Some(phase) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        let Some(w) = app.get_webview_window("main") else {
            continue;
        };
        match phase {
            "capture" | "act" => {
                if phase == "act" {
                    let _ = w.set_ignore_cursor_events(true);
                }
                if !EXCLUDED_BY_OS && !hid && w.is_visible().unwrap_or(false) {
                    hid = w.hide().is_ok();
                }
                let _ = open("POST", "/v1/fence/ack", None).await;
            }
            _ => {
                let _ = w.set_ignore_cursor_events(false);
                if hid {
                    let _ = w.show();
                    hid = false;
                }
            }
        }
    }
}
