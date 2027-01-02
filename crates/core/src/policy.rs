// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Which actions run freely, which get a second look from the verifier, and which need a person (ADR-0006).

use crate::action::{Action, Proposal, Risk};
use crate::keys::parse_combo;

const ENTER: i32 = 0xff0d;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Allow,
    /// Ask the verifier, which may escalate to [`Gate::Confirm`].
    Verify,
    Confirm,
}

pub fn gate(p: &Proposal) -> Gate {
    if matches!(
        p.action,
        Action::Done { .. }
            | Action::Fail { .. }
            | Action::Ask { .. }
            | Action::Zoom { .. }
            | Action::Focus { .. }
    ) {
        return Gate::Allow;
    }
    match p.risk {
        Risk::Destructive | Risk::Sending | Risk::Spending => Gate::Confirm,
        Risk::Low => Gate::Verify,
        // Enter submits forms and confirms dialogs, so a model that calls it harmless still gets checked.
        Risk::None if submits(&p.action) => Gate::Verify,
        Risk::None => Gate::Allow,
    }
}

fn submits(action: &Action) -> bool {
    match action {
        Action::Key { keys } => parse_combo(keys).is_some_and(|k| k.last() == Some(&ENTER)),
        Action::Type { text } => text.contains('\n'),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(risk: Risk, action: Action) -> Proposal {
        Proposal {
            id: None,
            intent: "x".into(),
            risk,
            action,
        }
    }
    fn click() -> Action {
        Action::Click {
            x: 1,
            y: 1,
            button: Default::default(),
            double: false,
        }
    }

    #[test]
    fn risk_classes_map_to_gates() {
        assert_eq!(gate(&p(Risk::None, click())), Gate::Allow);
        assert_eq!(gate(&p(Risk::Low, click())), Gate::Verify);
        for r in [Risk::Destructive, Risk::Sending, Risk::Spending] {
            assert_eq!(gate(&p(r, click())), Gate::Confirm);
        }
    }

    #[test]
    fn enter_is_verified_even_at_risk_none() {
        for keys in ["Enter", "ctrl+Return"] {
            assert_eq!(
                gate(&p(Risk::None, Action::Key { keys: keys.into() })),
                Gate::Verify,
                "{keys}"
            );
        }
        assert_eq!(
            gate(&p(
                Risk::None,
                Action::Type {
                    text: "a\nb".into()
                }
            )),
            Gate::Verify
        );
        assert_eq!(
            gate(&p(Risk::None, Action::Key { keys: "Tab".into() })),
            Gate::Allow
        );
    }

    #[test]
    fn done_and_fail_never_wait_on_anyone() {
        assert_eq!(
            gate(&p(
                Risk::Destructive,
                Action::Done {
                    summary: "s".into()
                }
            )),
            Gate::Allow
        );
    }
}
