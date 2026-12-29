// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

#[cfg(all(target_os = "linux", feature = "wayland"))]
pub mod gnome_wayland;
#[cfg(target_os = "linux")]
mod pixels;
#[cfg(target_os = "linux")]
pub mod x11;

/// An opened backend. `Computer` uses async fns in a trait, so it is not object safe; this enum stands in for a box.
#[cfg(target_os = "linux")]
pub enum Screen {
    #[cfg(feature = "wayland")]
    Wayland(gnome_wayland::GnomeWayland),
    X11(Box<x11::X11>),
}

#[cfg(target_os = "linux")]
impl crate::computer::Computer for Screen {
    async fn capture(&mut self) -> Result<crate::computer::Frame, crate::computer::ComputerError> {
        match self {
            #[cfg(feature = "wayland")]
            Screen::Wayland(c) => c.capture().await,
            Screen::X11(c) => c.capture().await,
        }
    }

    async fn perform(
        &mut self,
        a: &crate::computer::InputAction,
    ) -> Result<(), crate::computer::ComputerError> {
        match self {
            #[cfg(feature = "wayland")]
            Screen::Wayland(c) => c.perform(a).await,
            Screen::X11(c) => c.perform(a).await,
        }
    }
}

/// The backends there are. One variant per OS and display server; a new backend adds one here and one arm in `choose`.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    GnomeWayland,
    X11,
}

/// The session the process runs in: `XDG_SESSION_TYPE`, else Wayland if a Wayland display is set (an SSH shell into a
/// desktop session), else none.
pub fn current_session() -> Option<String> {
    std::env::var("XDG_SESSION_TYPE")
        .ok()
        .filter(|t| !t.is_empty())
        .or_else(|| std::env::var_os("WAYLAND_DISPLAY").map(|_| "wayland".to_owned()))
}

/// Picks the backend for an OS (`std::env::consts::OS`) and session type, or says what is missing and what to do.
/// Pure, so every pair is testable on any OS.
pub fn choose(os: &str, session: Option<&str>) -> Result<Kind, String> {
    match (os, session) {
        ("linux", Some("wayland")) => Ok(Kind::GnomeWayland),
        ("linux", Some("x11")) => Ok(Kind::X11),
        ("linux", Some(other)) => Err(format!("session type `{other}` is not a graphical session Kilat can drive; log in to a Wayland or X11 desktop")),
        ("linux", None) => Err("no graphical session found (XDG_SESSION_TYPE and WAYLAND_DISPLAY are unset); run from inside a desktop session".into()),
        ("windows" | "macos", _) => Err(format!("the {os} backend is not built yet (slices V6 and V7)")),
        (other, _) => Err(format!("{other} is not supported")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_os_and_session_pair_gets_a_backend_or_a_reason() {
        assert_eq!(choose("linux", Some("wayland")), Ok(Kind::GnomeWayland));
        let reason = |os, s| choose(os, s).unwrap_err();
        assert_eq!(choose("linux", Some("x11")), Ok(Kind::X11));
        assert!(reason("linux", Some("tty")).contains("`tty`"));
        assert!(reason("linux", None).contains("no graphical session"));
        assert!(reason("windows", None).contains("windows backend"));
        assert!(reason("macos", Some("aqua")).contains("macos backend"));
        assert!(reason("freebsd", None).contains("freebsd is not supported"));
    }
}
