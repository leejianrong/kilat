// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The screen as a list of named things with ids (ADR-0009): what a model with no image, or a weak one, acts on.
//! A [`Perceiver`] finds the elements; the loop numbers them and the model refers to them by `id`.

use crate::action::{Action, ActionError};
use crate::computer::{Frame, MouseButton};

/// The most elements listed to the model; the rest are counted, not shown.
const MAX_LISTED: usize = 120;
const MAX_NAME: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// Set by the loop: a counter that does not reset within a session, valid for one observation.
    pub id: u32,
    pub role: String,
    pub name: String,
    pub state: String,
    /// x, y, width, height in frame pixels.
    pub bounds: [u32; 4],
}

/// Finds the elements on a captured frame. OCR, the detector and the accessibility tree each implement it.
pub trait Perceiver: Send + Sync {
    fn observe(&self, frame: &Frame) -> Vec<Element>;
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
