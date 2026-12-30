// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

pub mod cua;
#[cfg(all(target_os = "linux", feature = "wayland"))]
pub mod gnome_wayland;
#[cfg(target_os = "linux")]
mod pixels;
#[cfg(target_os = "linux")]
pub mod x11;

/// An opened backend. `Computer` uses async fns in a trait, so it is not object safe; this enum stands in for a box.
pub enum Screen {
    #[cfg(all(target_os = "linux", feature = "wayland"))]
    Wayland(gnome_wayland::GnomeWayland),
    #[cfg(target_os = "linux")]
    X11(Box<x11::X11>),
    Cua(Box<cua::CuaProcess>),
}

impl crate::computer::Computer for Screen {
    async fn capture(&mut self) -> Result<crate::computer::Frame, crate::computer::ComputerError> {
        match self {
            #[cfg(all(target_os = "linux", feature = "wayland"))]
            Screen::Wayland(c) => c.capture().await,
            #[cfg(target_os = "linux")]
            Screen::X11(c) => c.capture().await,
            Screen::Cua(c) => c.capture().await,
        }
    }

    async fn perform(
        &mut self,
        a: &crate::computer::InputAction,
    ) -> Result<(), crate::computer::ComputerError> {
        match self {
            #[cfg(all(target_os = "linux", feature = "wayland"))]
            Screen::Wayland(c) => c.perform(a).await,
            #[cfg(target_os = "linux")]
            Screen::X11(c) => c.perform(a).await,
            Screen::Cua(c) => c.perform(a).await,
        }
    }
}

/// The backends there are. One variant per OS and display server; a new backend adds one here and one arm in `choose`.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    GnomeWayland,
    X11,
    /// Windows: the `cua-driver` process (`cua.rs`).
    CuaDriver,
}

/// The session the process runs in: `XDG_SESSION_TYPE` when it names a desktop, else Wayland if a Wayland display is
/// set, else X11 if `DISPLAY` is. A `tty` or unspecified type is what an SSH shell into a desktop session reports.
pub fn current_session() -> Option<String> {
    let var = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
    session_from(
        var("XDG_SESSION_TYPE").as_deref(),
        var("WAYLAND_DISPLAY").is_some(),
        var("DISPLAY").is_some(),
    )
}

fn session_from(kind: Option<&str>, wayland_display: bool, x_display: bool) -> Option<String> {
    match kind {
        Some(k) if k != "tty" && k != "unspecified" => Some(k.to_owned()),
        _ if wayland_display => Some("wayland".into()),
        _ if x_display => Some("x11".into()),
        _ => kind.map(str::to_owned),
    }
}

/// Picks the backend for an OS (`std::env::consts::OS`) and session type, or says what is missing and what to do.
/// Pure, so every pair is testable on any OS.
pub fn choose(os: &str, session: Option<&str>) -> Result<Kind, String> {
    match (os, session) {
        ("linux", Some("wayland")) => Ok(Kind::GnomeWayland),
        ("linux", Some("x11")) => Ok(Kind::X11),
        ("linux", Some(other)) => Err(format!("session type `{other}` is not a graphical session Kilat can drive; log in to a Wayland or X11 desktop")),
        ("linux", None) => Err("no graphical session found (XDG_SESSION_TYPE and WAYLAND_DISPLAY are unset); run from inside a desktop session".into()),
        ("windows", _) => Ok(Kind::CuaDriver),
        ("macos", _) => Err("the macos backend is not built yet (slice V7)".into()),
        (other, _) => Err(format!("{other} is not supported")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ssh_shell_into_a_desktop_finds_the_display_it_can_use() {
        assert_eq!(
            session_from(Some("x11"), true, true).as_deref(),
            Some("x11")
        );
        assert_eq!(
            session_from(Some("tty"), true, false).as_deref(),
            Some("wayland")
        );
        assert_eq!(
            session_from(Some("tty"), false, true).as_deref(),
            Some("x11")
        );
        assert_eq!(session_from(None, false, true).as_deref(), Some("x11"));
        assert_eq!(
            session_from(Some("unspecified"), false, false).as_deref(),
            Some("unspecified")
        );
        assert_eq!(session_from(None, false, false), None);
    }

    #[test]
    fn every_os_and_session_pair_gets_a_backend_or_a_reason() {
        assert_eq!(choose("linux", Some("wayland")), Ok(Kind::GnomeWayland));
        let reason = |os, s| choose(os, s).unwrap_err();
        assert_eq!(choose("linux", Some("x11")), Ok(Kind::X11));
        assert!(reason("linux", Some("tty")).contains("`tty`"));
        assert!(reason("linux", None).contains("no graphical session"));
        assert_eq!(choose("windows", None), Ok(Kind::CuaDriver));
        assert!(reason("macos", Some("aqua")).contains("macos backend"));
        assert!(reason("freebsd", None).contains("freebsd is not supported"));
    }
}
