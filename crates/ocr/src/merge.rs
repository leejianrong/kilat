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
            bounds: d.bounds,
        });
    }
    for (t, _) in texts.iter().zip(&claimed).filter(|(_, c)| !**c) {
        out.push(Element {
            id: 0,
            role: "text".into(),
            name: t.text.clone(),
            state: String::new(),
            bounds: t.bounds,
        });
    }
    out.sort_by_key(|e| (e.bounds[1] / 16, e.bounds[0]));
    out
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
