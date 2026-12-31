// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! What the tray icon says: a coloured dot on the app icon for working and for waiting on an answer.

use tauri::image::Image;
use tauri::AppHandle;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Idle,
    Working,
    Asking,
}

impl Status {
    /// The status a session event moves to, if it moves it.
    pub fn after(kind: &str) -> Option<Status> {
        match kind {
            "captured" | "acted" | "answered" => Some(Status::Working),
            "confirming" => Some(Status::Asking),
            "halted" => Some(Status::Idle),
            _ => None,
        }
    }

    fn dot(self) -> Option<[u8; 3]> {
        match self {
            Status::Idle => None,
            Status::Working => Some([0x22, 0xc5, 0x5e]),
            Status::Asking => Some([0xef, 0x44, 0x44]),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Status::Idle => "Kilat",
            Status::Working => "Kilat: working",
            Status::Asking => "Kilat: waiting for your answer",
        }
    }
}

/// The icon with a filled dot in the bottom-right corner (a quarter of the icon wide), or untouched for `None`.
fn with_dot(rgba: &[u8], w: u32, h: u32, dot: Option<[u8; 3]>) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let Some(c) = dot else { return out };
    let r = (w.min(h) / 4) as i64;
    let (cx, cy) = (w as i64 - r, h as i64 - r);
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if (x - cx).pow(2) + (y - cy).pow(2) <= r * r {
                let i = ((y * w as i64 + x) * 4) as usize;
                out[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }
    out
}

pub fn show(app: &AppHandle, status: Status) {
    let (Some(tray), Some(base)) = (app.tray_by_id("kilat"), app.default_window_icon()) else {
        return;
    };
    let rgba = with_dot(base.rgba(), base.width(), base.height(), status.dot());
    let _ = tray.set_icon(Some(Image::new_owned(rgba, base.width(), base.height())));
    let _ = tray.set_tooltip(Some(status.label()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_move_the_status() {
        assert_eq!(Status::after("confirming"), Some(Status::Asking));
        assert_eq!(Status::after("answered"), Some(Status::Working));
        assert_eq!(Status::after("halted"), Some(Status::Idle));
        assert_eq!(Status::after("invalid"), None);
    }

    #[test]
    fn the_dot_sits_in_the_bottom_right_and_idle_changes_nothing() {
        let blank = vec![0u8; 8 * 8 * 4];
        assert_eq!(with_dot(&blank, 8, 8, None), blank);
        let dotted = with_dot(&blank, 8, 8, Some([1, 2, 3]));
        assert_eq!(&dotted[(7 * 8 + 7) * 4..][..4], &[1, 2, 3, 255]);
        assert_eq!(&dotted[..4], &[0, 0, 0, 0]);
    }
}
