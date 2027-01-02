// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! OCR lines and detector boxes into one element list: a box that has text inside is a control named by that text, a box
//! with none is an icon, and text no box claims stays text.

use kilat_core::perceive::Element;

use crate::{Detection, TextBox};

/// A box holding this many lines is a panel, not a control.
const PANEL_LINES: usize = 3;
/// A box covering more of the frame than this is a panel.
const PANEL_AREA: f32 = 0.15;
/// Unnamed icons are kept only when the detector is this sure; OCR backs the named ones.
const ICON_MIN_SCORE: f32 = 0.3;

fn centre_in(t: &[u32; 4], b: &[u32; 4]) -> bool {
    let (cx, cy) = (t[0] + t[2] / 2, t[1] + t[3] / 2);
    cx >= b[0] && cx < b[0] + b[2] && cy >= b[1] && cy < b[1] + b[3]
}

fn area(b: &[u32; 4]) -> u64 {
    b[2] as u64 * b[3] as u64
}

/// Elements in reading order with `id` 0 (the loop numbers them).
pub fn compose(texts: &[TextBox], icons: &[Detection], width: u32, height: u32) -> Vec<Element> {
    let frame = width as f32 * height as f32;
    let mut claimed = vec![false; texts.len()];
    let mut out: Vec<Element> = Vec::new();
    // Smallest boxes first, so text goes to the tightest box around it.
    let mut order: Vec<&Detection> = icons.iter().collect();
    order.sort_by_key(|d| area(&d.bounds));
    for d in order {
        if area(&d.bounds) as f32 > frame * PANEL_AREA {
            continue;
        }
        let inside: Vec<usize> = (0..texts.len())
            .filter(|&i| !claimed[i] && centre_in(&texts[i].bounds, &d.bounds))
            .collect();
        if inside.len() >= PANEL_LINES || (inside.is_empty() && d.score < ICON_MIN_SCORE) {
            continue;
        }
        let mut lines: Vec<&TextBox> = inside.iter().map(|&i| &texts[i]).collect();
        lines.sort_by_key(|t| (t.bounds[1] / 8, t.bounds[0]));
        for &i in &inside {
            claimed[i] = true;
        }
        let name = lines
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        out.push(Element {
            id: 0,
            role: if name.is_empty() { "icon" } else { "button" }.into(),
            name,
            state: String::new(),
            region: String::new(),
            bounds: d.bounds,
        });
    }
    for (t, _) in texts.iter().zip(&claimed).filter(|(_, c)| !**c) {
        out.push(Element {
            id: 0,
            role: "text".into(),
            name: t.text.clone(),
            state: String::new(),
            region: String::new(),
            bounds: t.bounds,
        });
    }
    out.sort_by_key(|e| (e.bounds[1] / 16, e.bounds[0]));
    mark_popups(&mut out, width, height);
    out
}

/// Words a popup's buttons use. A popup needs one of them, so a toolbar or a keypad is never taken for a dialog.
const DIALOG_WORDS: [&str; 24] = [
    "ok",
    "cancel",
    "yes",
    "no",
    "close",
    "save",
    "restore",
    "start fresh",
    "accept",
    "reject",
    "allow",
    "block",
    "continue",
    "dismiss",
    "apply",
    "delete",
    "not now",
    "later",
    "discard",
    "retry",
    "got it",
    "skip",
    "agree",
    "decline",
];
/// How far apart, in pixels, things of one popup sit.
/// Dialog buttons are compact; a menu row that says "Save" spans a whole menu.
const MAX_BUTTON_W: u32 = 220;
const ROW_SLACK: i64 = 20;
const LINE_GAP: i64 = 60;
const BUTTON_GAP: i64 = 160;

fn is_dialog_button(e: &Element) -> bool {
    let n = e.name.trim().to_lowercase();
    // a menu row ("ctrl+s Save", "Save All" across a whole menu) is not a dialog button
    e.role == "button"
        && e.bounds[2] <= MAX_BUTTON_W
        && !n.contains('+')
        && DIALOG_WORDS
            .iter()
            .any(|w| n == *w || n.starts_with(&format!("{w} ")) || n.ends_with(&format!(" {w}")))
}

fn cy(b: &[u32; 4]) -> i64 {
    b[1] as i64 + b[3] as i64 / 2
}

fn union(a: [i64; 4], b: &[u32; 4]) -> [i64; 4] {
    let (x0, y0) = (a[0].min(b[0] as i64), a[1].min(b[1] as i64));
    let (x1, y1) = (
        a[2].max((b[0] + b[2]) as i64),
        a[3].max((b[1] + b[3]) as i64),
    );
    [x0, y0, x1, y1]
}

/// Tags the elements of a popup with region "dialog" (a box over the page) or "banner" (a wide strip at the top or bottom).
/// A popup is a row of dialog-word buttons with at least one plain text line above it, or to its left for a banner.
/// The detector does not box popups, so the extent comes from the text and buttons themselves.
fn mark_popups(els: &mut [Element], width: u32, height: u32) {
    let mut buttons: Vec<usize> = (0..els.len())
        .filter(|&i| is_dialog_button(&els[i]))
        .collect();
    buttons.sort_by_key(|&i| els[i].bounds[0]);
    let mut used = vec![false; buttons.len()];
    for start in 0..buttons.len() {
        if used[start] {
            continue;
        }
        // one row of buttons: same height band, neighbours close together, left to right
        let mut row = vec![buttons[start]];
        used[start] = true;
        for (k, &j) in buttons.iter().enumerate().skip(start + 1) {
            let last = &els[*row.last().unwrap()].bounds;
            let gap = els[j].bounds[0] as i64 - (last[0] + last[2]) as i64;
            if !used[k]
                && (cy(&els[j].bounds) - cy(&els[row[0]].bounds)).abs() <= ROW_SLACK
                && (0..=BUTTON_GAP).contains(&gap)
            {
                row.push(j);
                used[k] = true;
            }
        }
        let mut panel = row
            .iter()
            .fold([i64::MAX, i64::MAX, 0, 0], |a, &i| union(a, &els[i].bounds));
        let (mut body, mut words) = (0, 0);
        // text lines stacked above the row, each close to the one below; then text to the left on the same line
        loop {
            let above = (0..els.len())
                .filter(|&i| els[i].role == "text" && !row.contains(&i))
                .filter(|&i| {
                    let b = &els[i].bounds;
                    let bottom = (b[1] + b[3]) as i64;
                    let (cx, _) = (b[0] as i64 + b[2] as i64 / 2, 0);
                    bottom <= panel[1] + ROW_SLACK
                        && panel[1] - bottom <= LINE_GAP
                        && cx >= panel[0] - 60
                        && cx <= panel[2] + 60
                })
                .max_by_key(|&i| els[i].bounds[1] + els[i].bounds[3]);
            match above {
                Some(i) => {
                    panel = union(panel, &els[i].bounds);
                    body += 1;
                    words += els[i].name.split_whitespace().count();
                    els[i].region = "?".into(); // claimed; set for real below
                }
                None => break,
            }
            if body >= 6 {
                break;
            }
        }
        if body == 0 {
            let left = (0..els.len())
                .filter(|&i| els[i].role == "text" && !row.contains(&i))
                .find(|&i| {
                    let b = &els[i].bounds;
                    (cy(b) - cy(&els[row[0]].bounds)).abs() <= ROW_SLACK * 2
                        && (b[0] + b[2]) as i64 <= panel[0] + 10
                        && panel[0] - ((b[0] + b[2]) as i64) <= BUTTON_GAP
                });
            if let Some(i) = left {
                panel = union(panel, &els[i].bounds);
                body = 1;
                words += els[i].name.split_whitespace().count();
            }
        }
        for e in els.iter_mut().filter(|e| e.region == "?") {
            e.region.clear();
        }
        let (pw, ph) = (panel[2] - panel[0], panel[3] - panel[1]);
        if body == 0 || words < 3 || pw * ph > (width as i64 * height as i64) * 4 / 10 {
            continue;
        }
        let banner = pw * 10 >= width as i64 * 4
            && (panel[1] * 10 > height as i64 * 7 || panel[3] * 10 < height as i64 * 3);
        let name = if banner { "banner" } else { "dialog" };
        let pad = 24;
        let (x0, y0, x1, y1) = (
            panel[0] - pad,
            panel[1] - pad,
            panel[2] + pad,
            panel[3] + pad,
        );
        for e in els.iter_mut() {
            let (cx, cy) = (e.bounds[0] as i64 + e.bounds[2] as i64 / 2, cy(&e.bounds));
            if cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1 {
                e.region = name.into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str, b: [u32; 4]) -> TextBox {
        TextBox {
            text: s.into(),
            score: 0.9,
            bounds: b,
        }
    }
    fn icon(score: f32, b: [u32; 4]) -> Detection {
        Detection { score, bounds: b }
    }

    #[test]
    fn a_box_with_text_is_a_named_button_and_unclaimed_text_stays_text() {
        let texts = [
            text("Save", [110, 105, 40, 16]),
            text("Result 42", [400, 300, 90, 20]),
        ];
        let icons = [icon(0.2, [100, 100, 60, 30])]; // weak, but OCR backs it
        let els = compose(&texts, &icons, 1920, 1080);
        assert_eq!(els.len(), 2);
        assert_eq!(
            (els[0].role.as_str(), els[0].name.as_str()),
            ("button", "Save")
        );
        assert_eq!(
            (els[1].role.as_str(), els[1].name.as_str()),
            ("text", "Result 42")
        );
    }

    fn plain(s: &str, b: [u32; 4]) -> Element {
        Element {
            id: 0,
            role: "text".into(),
            name: s.into(),
            state: String::new(),
            region: String::new(),
            bounds: b,
        }
    }
    fn button(s: &str, b: [u32; 4]) -> Element {
        Element {
            id: 0,
            role: "button".into(),
            name: s.into(),
            state: String::new(),
            region: String::new(),
            bounds: b,
        }
    }

    #[test]
    fn a_session_prompt_and_a_cookie_bar_are_flagged_and_a_keypad_is_not() {
        let mut els = vec![
            plain("Espresso House", [99, 159, 247, 30]),
            plain("Restore your session?", [556, 415, 208, 27]),
            plain("You left this page open earlier.", [557, 461, 233, 22]),
            button("Restore", [560, 500, 58, 22]),
            button("Start fresh", [623, 500, 75, 22]),
            plain("We use cookies to make this site work", [78, 761, 471, 25]),
            button("Accept all", [563, 762, 70, 21]),
            button("Reject all", [650, 763, 65, 20]),
        ];
        mark_popups(&mut els, 1280, 800);
        let region = |n: &str| els.iter().find(|e| e.name == n).unwrap().region.clone();
        assert_eq!(region("Restore your session?"), "dialog");
        assert_eq!(region("Start fresh"), "dialog");
        assert_eq!(region("Accept all"), "banner");
        assert_eq!(region("We use cookies to make this site work"), "banner");
        assert_eq!(region("Espresso House"), "");

        let mut keys: Vec<Element> = (0..12)
            .map(|i| {
                button(
                    &format!("{i}"),
                    [100 + (i % 4) * 70, 300 + (i / 4) * 50, 60, 40],
                )
            })
            .collect();
        keys.push(button("Close", [100, 260, 60, 30]));
        keys.push(plain("Calculator", [100, 200, 90, 20]));
        mark_popups(&mut keys, 1920, 1080);
        assert!(
            keys.iter().all(|e| e.region.is_empty())
                || keys.iter().filter(|e| !e.region.is_empty()).count() < 4
        );
    }

    #[test]
    fn weak_unnamed_boxes_and_panels_are_dropped_and_strong_ones_become_icons() {
        let texts = [
            text("a", [20, 20, 30, 10]),
            text("b", [20, 40, 30, 10]),
            text("c", [20, 60, 30, 10]),
        ];
        let icons = [
            icon(0.9, [10, 10, 200, 100]), // holds three lines: a panel
            icon(0.1, [800, 500, 20, 20]), // weak and unnamed
            icon(0.6, [900, 500, 20, 20]), // an icon
            icon(0.9, [0, 0, 1900, 1000]), // most of the frame
        ];
        let els = compose(&texts, &icons, 1920, 1080);
        let roles: Vec<&str> = els.iter().map(|e| e.role.as_str()).collect();
        assert_eq!(roles, ["text", "text", "text", "icon"]);
    }
}
