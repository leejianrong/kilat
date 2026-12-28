// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! One run at a time, `kilat stop`, and the GNOME shortcut that calls it (ADR-0006).

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use tokio::sync::Notify;

const SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const KEY_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/kilat-stop/";

fn pid_file() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(crate::state_dir)
        .join("kilat-run.pid")
}

fn is_kilat(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "kilat")
}

fn running_pid() -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(pid_file())
        .ok()?
        .trim()
        .parse()
        .ok()?;
    is_kilat(pid).then_some(pid)
}

/// Held while a run is active; removes the pid file when dropped.
pub struct Lock;

impl Lock {
    pub fn acquire() -> Result<Lock, String> {
        if let Some(pid) = running_pid() {
            return Err(format!(
                "another kilat run is active (pid {pid}); `kilat stop` ends it"
            ));
        }
        let path = pid_file();
        std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(|e| e.to_string())?;
        std::fs::write(&path, std::process::id().to_string()).map_err(|e| e.to_string())?;
        Ok(Lock)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(pid_file());
    }
}

/// Fires when this process gets SIGTERM (from `kilat stop`) or SIGINT (Ctrl-C).
pub fn stop_signal() -> Result<Arc<Notify>, String> {
    use tokio::signal::unix::{signal, SignalKind};
    let stop = Arc::new(Notify::new());
    let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    let mut int = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
    let fire = stop.clone();
    tokio::spawn(async move {
        tokio::select! { _ = term.recv() => {}, _ = int.recv() => {} }
        fire.notify_one();
    });
    Ok(stop)
}

/// `kilat stop`: asks the active run to halt. Returns the pid it signalled.
pub fn stop() -> Result<u32, String> {
    let pid = running_pid().ok_or("no kilat run is active")?;
    let ok = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(pid)
    } else {
        Err(format!("could not signal pid {pid}"))
    }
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

    #[test]
    fn a_pid_that_is_not_kilat_is_not_a_run() {
        assert!(
            !is_kilat(std::process::id()),
            "the test binary is not named kilat"
        );
        assert!(!is_kilat(u32::MAX));
    }
}
