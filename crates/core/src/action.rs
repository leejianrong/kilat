// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! What the model may ask for, and the one place it is checked and mapped to real input (ADR-0004).

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::computer::{InputAction, MouseButton};
use crate::geometry::Scale;
use crate::keys::parse_combo;

const MAX_TYPE_CHARS: usize = 2000;
const MAX_WAIT_MS: u32 = 10_000;
const MAX_SCROLL_STEPS: i32 = 30;

/// An action as the model writes it. Coordinates are pixels of the frame the model saw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Click {
        x: u32,
        y: u32,
        #[serde(default)]
        button: MouseButton,
        #[serde(default)]
        double: bool,
    },
    Drag {
        from_x: u32,
        from_y: u32,
        to_x: u32,
        to_y: u32,
    },
    /// Positive `steps` scroll down.
    Scroll {
        x: u32,
        y: u32,
        steps: i32,
    },
    Type {
        text: String,
    },
    /// A key or combo such as "Enter" or "ctrl+l".
    Key {
        keys: String,
    },
    Wait {
        ms: u32,
    },
    Done {
        summary: String,
    },
    Fail {
        reason: String,
    },
    /// Looks closer: the next observation shows this box of the screen enlarged.
    Zoom {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
    },
    /// Text mode: the next list shows only this region (one of `perceive::REGIONS`), in full; "all" shows everything.
    Focus {
        region: String,
    },
    /// Ends the run with a question for the person, for a task that leaves a choice the model cannot settle.
    Ask {
        question: String,
    },
}

/// What the model says an action could do. Declared by the model, so it is checked by [`crate::policy`], not trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    None,
    /// Changes something but is easy to undo, such as typing text.
    Low,
    Destructive,
    /// Sends data out of this computer: a message, a form, a post.
    Sending,
    Spending,
}

/// An action with the model's stated reason and risk. Both are required.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub intent: String,
    pub risk: Risk,
    /// An element of the latest list to act on instead of `x` and `y` (click, type, scroll); see [`crate::perceive`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    #[serde(flatten)]
    pub action: Action,
}

impl Proposal {
    /// Reads a model's JSON. A click or scroll that names an `id` needs no point, so it gets a placeholder the loop replaces.
    pub fn from_value(mut v: serde_json::Value) -> Result<Self, serde_json::Error> {
        if let Some(o) = v.as_object_mut() {
            let pointer = matches!(
                o.get("action").and_then(|a| a.as_str()),
                Some("click" | "scroll")
            );
            if pointer && o.contains_key("id") {
                o.entry("x").or_insert(0.into());
                o.entry("y").or_insert(0.into());
            }
        }
        serde_json::from_value(v)
    }

    pub fn parse(raw: &str) -> Result<Self, serde_json::Error> {
        Self::from_value(serde_json::from_str(raw)?)
    }
}

/// A checked action, ready for the loop to carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Input(InputAction),
    Wait(Duration),
    Done(String),
    Fail(String),
    Ask(String),
    /// A box of the frame to enlarge for the next observation: x, y, width, height.
    Zoom([u32; 4]),
    /// A region name for the next element list, or "all".
    Focus(String),
}

/// The message goes back to the model so it can correct itself.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ActionError {
    #[error("point ({0}, {1}) is outside the screenshot; x must be 0 to {2} and y 0 to {3}")]
    OutOfBounds(u32, u32, u32, u32),
    #[error("text must be 1 to {MAX_TYPE_CHARS} characters")]
    BadText,
    #[error(
        "unknown key or combo '{0}'; use names like Enter, Tab, Escape, Space, arrows, Home, End, PageUp, PageDown, F1-F12, super, or combos like ctrl+l"
    )]
    BadKeys(String),
    #[error("scroll steps must be between -{MAX_SCROLL_STEPS} and {MAX_SCROLL_STEPS} and not 0")]
    BadScroll,
    #[error("wait must be at most {MAX_WAIT_MS} ms")]
    BadWait,
    #[error(
        "no such region \"{0}\"; use one of: dialog, banner, top strip, left column, main area, bottom strip, all"
    )]
    BadRegion(String),
    #[error("focus needs the element list, which this run does not have")]
    NoFocus,
    #[error("the zoom box must lie inside the screenshot ({0} x {1}) and be at least 16 px on each side")]
    BadZoom(u32, u32),
    #[error(
        "zoom is not available when coordinates are on a relative grid or there is no screenshot"
    )]
    NoZoom,
    #[error("there is no element [{0}] in the latest list; ids belong to one step, so use one from the list you were just given, or x and y")]
    NoElement(u32),
    #[error("only click, type and scroll accept an id")]
    IdNotHere,
}

impl Action {
    pub fn resolve(&self, scale: &Scale) -> Result<Step, ActionError> {
        let point = |x: u32, y: u32| {
            scale.to_screen(x, y).ok_or(ActionError::OutOfBounds(
                x,
                y,
                scale.frame_w.saturating_sub(1),
                scale.frame_h.saturating_sub(1),
            ))
        };
        Ok(match self {
            Action::Click {
                x,
                y,
                button,
                double,
            } => {
                let (x, y) = point(*x, *y)?;
                Step::Input(InputAction::Click {
                    x,
                    y,
                    button: *button,
                    count: if *double { 2 } else { 1 },
                })
            }
            Action::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
            } => Step::Input(InputAction::Drag {
                from: point(*from_x, *from_y)?,
                to: point(*to_x, *to_y)?,
            }),
            Action::Scroll { x, y, steps } => {
                if *steps == 0 || steps.abs() > MAX_SCROLL_STEPS {
                    return Err(ActionError::BadScroll);
                }
                let (x, y) = point(*x, *y)?;
                Step::Input(InputAction::Scroll {
                    x,
                    y,
                    steps: *steps,
                })
            }
            Action::Type { text } => {
                if text.is_empty() || text.chars().count() > MAX_TYPE_CHARS {
                    return Err(ActionError::BadText);
                }
                Step::Input(InputAction::TypeText(text.clone()))
            }
            Action::Key { keys } => Step::Input(InputAction::Keys(
                parse_combo(keys).ok_or_else(|| ActionError::BadKeys(keys.clone()))?,
            )),
            Action::Wait { ms } if *ms > MAX_WAIT_MS => return Err(ActionError::BadWait),
            Action::Wait { ms } => Step::Wait(Duration::from_millis(u64::from(*ms))),
            Action::Done { summary } => Step::Done(summary.clone()),
            Action::Fail { reason } => Step::Fail(reason.clone()),
            Action::Ask { question } => Step::Ask(question.clone()),
            Action::Focus { region } => {
                let r = region.trim().to_lowercase();
                if r != "all" && !crate::perceive::REGIONS.contains(&r.as_str()) {
                    return Err(ActionError::BadRegion(region.clone()));
                }
                Step::Focus(r)
            }
            Action::Zoom { x, y, w, h } => {
                if *w < 16 || *h < 16 || x + w > scale.frame_w || y + h > scale.frame_h {
                    return Err(ActionError::BadZoom(scale.frame_w, scale.frame_h));
                }
                Step::Zoom([*x, *y, *w, *h])
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale() -> Scale {
        Scale {
            frame_w: 1000,
            frame_h: 500,
            screen_w: 2000,
            screen_h: 1000,
        }
    }

    fn parse(json: &str) -> Action {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn proposals_need_intent_and_risk() {
        let ok = r#"{"intent":"open it","risk":"none","action":"click","x":1,"y":2}"#;
        let p: Proposal = serde_json::from_str(ok).unwrap();
        assert_eq!((p.risk, p.intent.as_str()), (Risk::None, "open it"));
        for missing in [
            r#"{"risk":"none","action":"wait","ms":1}"#,
            r#"{"intent":"x","action":"wait","ms":1}"#,
        ] {
            assert!(
                serde_json::from_str::<Proposal>(missing).is_err(),
                "{missing}"
            );
        }
        assert!(serde_json::from_str::<Proposal>(
            r#"{"intent":"x","risk":"huge","action":"wait","ms":1}"#
        )
        .is_err());
        assert_eq!(
            serde_json::to_string(&p).unwrap().matches("intent").count(),
            1
        );
    }

    #[test]
    fn click_maps_to_screen_and_defaults() {
        let step = parse(r#"{"action":"click","x":500,"y":250}"#)
            .resolve(&scale())
            .unwrap();
        assert_eq!(
            step,
            Step::Input(InputAction::Click {
                x: 1000,
                y: 500,
                button: MouseButton::Left,
                count: 1
            })
        );
        let step = parse(r#"{"action":"click","x":0,"y":0,"button":"right","double":true}"#)
            .resolve(&scale())
            .unwrap();
        assert_eq!(
            step,
            Step::Input(InputAction::Click {
                x: 0,
                y: 0,
                button: MouseButton::Right,
                count: 2
            })
        );
    }

    #[test]
    fn rejects_out_of_bounds_points() {
        let err = parse(r#"{"action":"click","x":1000,"y":0}"#)
            .resolve(&scale())
            .unwrap_err();
        assert_eq!(err, ActionError::OutOfBounds(1000, 0, 999, 499));
        let drag = r#"{"action":"drag","from_x":0,"from_y":0,"to_x":5,"to_y":999}"#;
        assert_eq!(
            parse(drag).resolve(&scale()).unwrap_err(),
            ActionError::OutOfBounds(5, 999, 999, 499)
        );
    }

    #[test]
    fn rejects_bad_text_keys_scroll_and_wait() {
        let bad = |json: &str| parse(json).resolve(&scale()).unwrap_err();
        assert_eq!(bad(r#"{"action":"type","text":""}"#), ActionError::BadText);
        assert_eq!(
            bad(r#"{"action":"key","keys":"hyper+q"}"#),
            ActionError::BadKeys("hyper+q".into())
        );
        assert_eq!(
            bad(r#"{"action":"scroll","x":1,"y":1,"steps":0}"#),
            ActionError::BadScroll
        );
        assert_eq!(
            bad(r#"{"action":"scroll","x":1,"y":1,"steps":31}"#),
            ActionError::BadScroll
        );
        assert_eq!(bad(r#"{"action":"wait","ms":10001}"#), ActionError::BadWait);
    }

    #[test]
    fn unknown_action_names_do_not_parse() {
        assert!(serde_json::from_str::<Action>(r#"{"action":"teleport","x":1,"y":1}"#).is_err());
    }

    #[test]
    fn done_fail_and_wait_resolve() {
        assert_eq!(
            parse(r#"{"action":"done","summary":"ok"}"#)
                .resolve(&scale())
                .unwrap(),
            Step::Done("ok".into())
        );
        assert_eq!(
            parse(r#"{"action":"fail","reason":"no"}"#)
                .resolve(&scale())
                .unwrap(),
            Step::Fail("no".into())
        );
        assert_eq!(
            parse(r#"{"action":"ask","question":"Which one?"}"#)
                .resolve(&scale())
                .unwrap(),
            Step::Ask("Which one?".into())
        );
        assert_eq!(
            parse(r#"{"action":"wait","ms":500}"#)
                .resolve(&scale())
                .unwrap(),
            Step::Wait(Duration::from_millis(500))
        );
    }
}
