// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The companion window: three sizes, an always-on-top pin, and where it was last left. The page picks a mode and a pin
//! setting; this side applies them and keeps them across launches in `window.json` under the app's config directory.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{Manager, PhysicalPosition, State, WebviewWindow, WindowEvent};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Pill,
    Chat,
    #[default]
    Full,
}

impl Mode {
    fn size(self) -> (f64, f64) {
        match self {
            Mode::Pill => (360.0, 72.0),
            Mode::Chat => (360.0, 520.0),
            Mode::Full => (520.0, 720.0),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Saved {
    pub mode: Mode,
    pub pinned: bool,
    pub pos: Option<(i32, i32)>,
}

pub type Shared = Mutex<Saved>;

/// Wayland compositors do not let a client keep its window on top (GNOME has no protocol for it), so the pin is only
/// offered where it works: X11, Windows, macOS, and Wayland sessions forced onto XWayland.
fn pin_supported(session: Option<&str>, gdk_backend: Option<&str>) -> bool {
    !cfg!(target_os = "linux") || session != Some("wayland") || gdk_backend == Some("x11")
}

fn pin_works() -> bool {
    pin_supported(
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        std::env::var("GDK_BACKEND").ok().as_deref(),
    )
}

fn file(w: &WebviewWindow) -> Option<PathBuf> {
    Some(
        w.app_handle()
            .path()
            .app_config_dir()
            .ok()?
            .join("window.json"),
    )
}

fn save(w: &WebviewWindow, s: &Saved) {
    if let Some(f) = file(w) {
        let _ = std::fs::create_dir_all(f.parent().expect("a file in a directory"));
        let _ = std::fs::write(f, serde_json::to_vec(s).unwrap_or_default());
    }
}

pub fn load(w: &WebviewWindow) -> Saved {
    file(w)
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn resize(w: &WebviewWindow, mode: Mode) {
    let (width, height) = mode.size();
    let _ = w.set_size(tauri::LogicalSize::new(width, height));
}

/// Applies the saved state to the window at startup and keeps the position up to date from then on.
pub fn restore(w: &WebviewWindow) {
    let s = load(w);
    resize(w, s.mode);
    if let Some((x, y)) = s.pos {
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    if s.pinned && pin_works() {
        let _ = w.set_always_on_top(true);
    }
    let _ = w.set_content_protected(crate::fence::EXCLUDED_BY_OS);
    w.app_handle().manage(Mutex::new(s));
    let win = w.clone();
    w.on_window_event(move |e| match e {
        WindowEvent::Moved(p) => {
            let state = win.state::<Shared>();
            let mut s = state.lock().expect("window state");
            s.pos = Some((p.x, p.y));
            save(&win, &s);
        }
        // Closing hides the window; the tray brings it back and its Quit ends the app.
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let _ = win.hide();
        }
        _ => {}
    });
}

#[derive(Serialize)]
pub struct View {
    mode: Mode,
    pinned: bool,
    pin_supported: bool,
}

#[tauri::command]
pub fn window_state(state: State<Shared>) -> View {
    let s = state.lock().expect("window state");
    View {
        mode: s.mode,
        pinned: s.pinned,
        pin_supported: pin_works(),
    }
}

#[tauri::command]
pub fn set_mode(window: WebviewWindow, state: State<Shared>, mode: Mode) {
    resize(&window, mode);
    let mut s = state.lock().expect("window state");
    s.mode = mode;
    save(&window, &s);
}

#[tauri::command]
pub fn set_pin(window: WebviewWindow, state: State<Shared>, on: bool) -> Result<(), String> {
    if on && !pin_works() {
        return Err("This desktop does not let an app stay on top of other windows.".into());
    }
    window.set_always_on_top(on).map_err(|e| e.to_string())?;
    let mut s = state.lock().expect("window state");
    s.pinned = on;
    save(&window, &s);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pin_is_refused_only_on_a_native_wayland_session() {
        assert!(pin_supported(Some("x11"), None));
        assert!(pin_supported(None, None));
        assert!(pin_supported(Some("wayland"), Some("x11")));
        assert_eq!(
            pin_supported(Some("wayland"), None),
            !cfg!(target_os = "linux")
        );
    }

    #[test]
    fn saved_state_round_trips_and_a_bad_file_means_defaults() {
        let s = Saved {
            mode: Mode::Pill,
            pinned: true,
            pos: Some((-20, 40)),
        };
        let back: Saved = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(
            serde_json::from_slice::<Saved>(b"{}")
                .unwrap_or_default()
                .mode,
            Mode::Full
        );
        assert_eq!(Mode::Pill.size(), (360.0, 72.0));
    }
}
