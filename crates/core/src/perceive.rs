// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The screen as a list of named things with ids (ADR-0009): what a model with no image, or a weak one, acts on.
//! A [`Perceiver`] finds the elements; the loop numbers them and the model refers to them by `id`.

use crate::action::{Action, ActionError};
use crate::computer::{Frame, MouseButton};
use serde::{Deserialize, Serialize};

/// The most elements listed to the model; the rest are counted, not shown.
const MAX_LISTED: usize = 120;
const MAX_NAME: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Element {
    /// Set by the loop: a counter that does not reset within a session, valid for one observation.
    pub id: u32,
    pub role: String,
    pub name: String,
    pub state: String,
    /// "dialog" or "banner" when the element sits in a popup over the page; empty means the region follows from position.
    pub region: String,
    /// x, y, width, height in frame pixels.
    pub bounds: [u32; 4],
}

/// Finds the elements on a captured frame. OCR, the detector and the accessibility tree each implement it.
pub trait Perceiver: Send + Sync {
    fn observe(&self, frame: &Frame) -> Vec<Element>;

    /// The elements plus what the models returned before merging, for the trace. Perceivers with nothing more to say
    /// keep this default.
    fn observe_raw(&self, frame: &Frame) -> (Vec<Element>, Option<Raw>) {
        (self.observe(frame), None)
    }
}

/// One box from a model: a text line (with its text) or a detector box (text empty).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawBox {
    pub text: String,
    pub score: f32,
    /// x, y, width, height in frame pixels.
    pub bounds: [u32; 4],
}

/// What OCR and the detector returned for one frame, and how long each took.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Raw {
    pub ocr: Vec<RawBox>,
    pub detector: Vec<RawBox>,
    pub ocr_ms: u64,
    pub detect_ms: u64,
    /// The accessibility tree read (absent when there is no tree source): how long, and how many on-screen nodes.
    #[serde(default)]
    pub tree_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_nodes: Option<usize>,
    /// The process's resident memory in MB before and after this frame (0 where it cannot be read), to see what grows.
    #[serde(default)]
    pub rss_mb: [u64; 2],
}

/// The list as the model reads it: one line per element, a count for what was cut, and an explicit empty case.
pub fn render(elements: &[Element], text_only: bool) -> String {
    if elements.is_empty() {
        return if text_only {
            "Elements: none found. Try a key, scroll or wait, then look again.".into()
        } else {
            "Elements: none found. Use x and y on the screenshot.".into()
        };
    }
    let mut out = String::from(
        "Elements (ids are valid for this step only; click, type and scroll take \"id\" in place of x and y):",
    );
    for e in elements.iter().take(MAX_LISTED) {
        let name: String = e.name.chars().take(MAX_NAME).collect();
        out.push_str(&format!("\n[{}] {} \"{}\"", e.id, e.role, name));
        if !e.state.is_empty() {
            out.push(' ');
            out.push_str(&e.state);
        }
    }
    if elements.len() > MAX_LISTED {
        out.push_str(&format!(
            "\n({} more not shown)",
            elements.len() - MAX_LISTED
        ));
    }
    out
}

/// Where on the screen an element sits, by its centre: the coarse regions a model can name. Position only, so it works
/// with OCR and the detector alone; a tree source can replace it with real panes later.
pub fn position_region(b: [u32; 4], width: u32, height: u32) -> &'static str {
    let (cx, cy) = (b[0] + b[2] / 2, b[1] + b[3] / 2);
    if cy * 100 < height * 8 {
        "top strip"
    } else if cy * 100 > height * 94 {
        "bottom strip"
    } else if cx * 100 < width * 7 {
        "left column"
    } else {
        "main area"
    }
}

/// The region names `render_map` groups by and the `focus` action accepts (plus "all"). Popups come first.
pub const REGIONS: [&str; 7] = [
    "windows",
    "dialog",
    "banner",
    "top strip",
    "left column",
    "main area",
    "bottom strip",
];

/// Rows shown when the model has focused one region.
pub const FOCUS_CAP: usize = 120;

fn region_name(e: &Element, width: u32, height: u32) -> &str {
    if e.region.is_empty() {
        position_region(e.bounds, width, height)
    } else {
        &e.region
    }
}

/// The screen for a model that sees no image: a region map with counts, then at most `cap` rows grouped by region, each
/// `[id] role "name" x,y WxH`. Named rows (controls and text) win a place before unnamed icons; what does
/// not fit is counted. Elements keep their ids, so a hidden one is still addressable.
pub fn render_map(
    elements: &[Element],
    width: u32,
    height: u32,
    cap: usize,
    focus: Option<&str>,
) -> String {
    if elements.is_empty() {
        return "Elements: none found. Try a key, scroll or wait, then look again.".into();
    }
    // Anything with a name (a button, a line of page text) outranks an unnamed icon when the list is cut.
    let region = |e: &Element| region_name(e, width, height).to_owned();
    // A popup is never cut: it blocks the page behind it.
    let rank = |e: &Element| match region(e).as_str() {
        "windows" | "dialog" | "banner" => 0,
        _ => 1 + u8::from(e.name.is_empty()),
    };
    let mut order: Vec<usize> = (0..elements.len())
        .filter(|&i| focus.is_none_or(|f| region(&elements[i]) == f))
        .collect();
    order.sort_by_key(|&i| (rank(&elements[i]), i));
    let cap = if focus.is_some() { FOCUS_CAP } else { cap };
    let shown: std::collections::HashSet<usize> = order.iter().take(cap).copied().collect();

    let mut out = format!("Screen {width}x{height}. Regions:");
    for r in REGIONS {
        let n = elements.iter().filter(|e| region(e) == r).count();
        if n > 0 {
            out.push_str(&format!("\n  {r}: {n}"));
        }
    }
    out.push_str("\nElements (ids are valid for this step only; click, type and scroll take \"id\" in place of x and y):");
    for r in REGIONS {
        let rows: Vec<&Element> = elements
            .iter()
            .enumerate()
            .filter(|(i, e)| shown.contains(i) && region(e) == r)
            .map(|(_, e)| e)
            .collect();
        if rows.is_empty() {
            continue;
        }
        // a popup is named by its first line of text
        let title = rows
            .iter()
            .find(|e| e.role == "text")
            .filter(|_| matches!(r, "dialog" | "banner"));
        match title {
            Some(t) => out.push_str(&format!(
                "\n-- {r} \"{}\" --",
                t.name.chars().take(MAX_NAME).collect::<String>()
            )),
            None => out.push_str(&format!("\n-- {r} --")),
        }
        for e in rows {
            let name: String = e.name.chars().take(MAX_NAME).collect();
            let [x, y, w, h] = e.bounds;
            let state = if e.state.is_empty() {
                String::new()
            } else {
                format!(" {}", e.state)
            };
            out.push_str(&format!(
                "\n[{}] {} \"{}\"{state} {x},{y} {w}x{h}",
                e.id, e.role, name
            ));
        }
    }
    let hidden = elements.len() - shown.len();
    if let Some(f) = focus {
        out.push_str(&format!(
            "\n(only the {f} is listed; {hidden} elsewhere or cut. Act, or focus \"all\" for the whole screen.)"
        ));
    } else if hidden > 0 {
        out.push_str(&format!(
            "\n({hidden} more not shown; focus a region to see it in full)"
        ));
    }
    out
}

/// The action with the element's centre filled in, plus a click to send first when typing into it.
pub fn element_action(
    elements: &[Element],
    id: u32,
    action: &Action,
) -> Result<(Action, Option<Action>), ActionError> {
    let e = elements
        .iter()
        .find(|e| e.id == id)
        .ok_or(ActionError::NoElement(id))?;
    let (x, y) = (e.bounds[0] + e.bounds[2] / 2, e.bounds[1] + e.bounds[3] / 2);
    match action {
        Action::Click { button, double, .. } => Ok((
            Action::Click {
                x,
                y,
                button: *button,
                double: *double,
            },
            None,
        )),
        Action::Scroll { steps, .. } => Ok((
            Action::Scroll {
                x,
                y,
                steps: *steps,
            },
            None,
        )),
        Action::Type { text } => Ok((
            Action::Type { text: text.clone() },
            Some(Action::Click {
                x,
                y,
                button: MouseButton::Left,
                double: false,
            }),
        )),
        _ => Err(ActionError::IdNotHere),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: u32, name: &str) -> Element {
        Element {
            id,
            role: "button".into(),
            name: name.into(),
            state: String::new(),
            region: String::new(),
            bounds: [10, 20, 30, 10],
        }
    }

    #[test]
    fn a_list_has_one_line_per_element_a_count_for_the_cut_and_an_explicit_empty_case() {
        let many: Vec<Element> = (1..=MAX_LISTED as u32 + 5).map(|i| el(i, "ok")).collect();
        let text = render(&many, true);
        assert!(text.contains("[1] button \"ok\"") && text.ends_with("(5 more not shown)"));
        assert!(render(&[], true).contains("none found"));
    }

    #[test]
    fn the_map_counts_regions_and_keeps_named_rows_over_unnamed_icons_when_it_cuts() {
        let mk = |id, role: &str, name: &str, b| Element {
            id,
            role: role.into(),
            name: name.into(),
            state: String::new(),
            region: String::new(),
            bounds: b,
        };
        let els = [
            mk(1, "text", "Title", [500, 2, 80, 20]),
            mk(2, "icon", "", [5, 300, 20, 20]),
            mk(3, "button", "Save", [900, 500, 60, 20]),
        ];
        let t = render_map(&els, 1920, 1080, 2, None);
        assert!(
            t.contains("top strip: 1")
                && t.contains("left column: 1")
                && t.contains("main area: 1")
        );
        assert!(
            t.contains("[3] button \"Save\" 900,500 60x20") && t.contains("[1] text \"Title\"")
        );
        assert!(!t.contains("[2]") && t.contains("(1 more not shown"));
        let f = render_map(&els, 1920, 1080, 2, Some("main area"));
        assert!(f.contains("[3] button") && !f.contains("[2]") && f.contains("only the main area"));
    }

    #[test]
    fn an_id_becomes_the_element_centre_and_typing_clicks_it_first() {
        let els = [el(7, "Save")];
        let click = Action::Click {
            x: 0,
            y: 0,
            button: MouseButton::Left,
            double: true,
        };
        let (a, pre) = element_action(&els, 7, &click).unwrap();
        assert_eq!(
            a,
            Action::Click {
                x: 25,
                y: 25,
                button: MouseButton::Left,
                double: true
            }
        );
        assert!(pre.is_none());
        let (_, pre) = element_action(&els, 7, &Action::Type { text: "hi".into() }).unwrap();
        assert!(matches!(pre, Some(Action::Click { x: 25, y: 25, .. })));
        assert_eq!(
            element_action(&els, 8, &click),
            Err(ActionError::NoElement(8))
        );
        assert_eq!(
            element_action(&els, 7, &Action::Wait { ms: 1 }),
            Err(ActionError::IdNotHere)
        );
    }

    #[test]
    fn a_click_with_only_an_id_parses() {
        let p = crate::action::Proposal::parse(
            r#"{"intent":"x","risk":"none","action":"click","id":4}"#,
        )
        .unwrap();
        assert_eq!(p.id, Some(4));
    }
}
