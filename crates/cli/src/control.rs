// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Ctrl-C and SIGTERM as a stop request, and the GNOME shortcut that runs `kilat stop` (ADR-0006).

use std::process::Command;
use std::sync::Arc;

use tokio::sync::Notify;

const SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const KEY_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/kilat-stop/";

/// Fires when this process gets SIGTERM (from `kilat stop`) or SIGINT (Ctrl-C); on Windows, Ctrl-C only.
pub fn stop_signal() -> Result<Arc<Notify>, String> {
    let stop = Arc::new(Notify::new());
    let fire = stop.clone();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
        let mut int = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
            fire.notify_one();
        });
    }
    #[cfg(windows)]
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        fire.notify_one();
    });
    Ok(stop)
}

/// Adds `path` to a GVariant string list as printed by gsettings (`@as []` or `['/a/', '/b/']`).
fn add_binding(current: &str, path: &str) -> String {
    let items: Vec<&str> = current
        .trim()
        .trim_start_matches("@as")
        .trim()
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(|i| i.trim().trim_matches('\''))
        .filter(|i| !i.is_empty())
        .collect();
    if items.contains(&path) {
        return format!(
            "[{}]",
            items
                .iter()
                .map(|i| format!("'{i}'"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let all: Vec<String> = items
        .iter()
        .chain([&path])
        .map(|i| format!("'{i}'"))
        .collect();
    format!("[{}]", all.join(", "))
}

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gsettings")
        .args(args)
        .output()
        .map_err(|e| format!("gsettings: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Binds `binding` to `kilat stop` as a GNOME custom shortcut. This changes the user's desktop settings.
pub fn install_shortcut(binding: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let list = add_binding(
        &gsettings(&["get", SCHEMA, "custom-keybindings"])?,
        KEY_PATH,
    );
    let entry = format!("{SCHEMA}.custom-keybinding:{KEY_PATH}");
    gsettings(&["set", &entry, "name", "Kilat stop"])?;
    gsettings(&["set", &entry, "command", &format!("{} stop", exe.display())])?;
    gsettings(&["set", &entry, "binding", binding])?;
    gsettings(&["set", SCHEMA, "custom-keybindings", &list])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_list_is_extended_once() {
        assert_eq!(add_binding("@as []", "/k/"), "['/k/']");
        assert_eq!(
            add_binding("['/a/', '/b/']", "/k/"),
            "['/a/', '/b/', '/k/']"
        );
        assert_eq!(add_binding("['/a/', '/k/']", "/k/"), "['/a/', '/k/']");
    }
}
