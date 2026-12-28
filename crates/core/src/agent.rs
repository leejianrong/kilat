// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The observe, decide, act loop (ADR-0004). It ends in exactly one [`Halt`] and reports every step to an observer.

use std::time::{Duration, Instant};

use serde::Serialize;

use crate::action::{Action, Step};
use crate::computer::Computer;
use crate::geometry::Scale;
use crate::provider::{Message, Part, Provider, ProviderError, Role};

/// Consecutive unusable replies tolerated before giving up. Each one is shown back to the model.
const MAX_INVALID: u32 = 2;
/// Screenshots kept in the history sent to the model; older turns keep their text only.
const FRAMES_KEPT: usize = 3;

#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub max_steps: u32,
    pub max_time: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "halt", content = "detail", rename_all = "snake_case")]
pub enum Halt {
    Done(String),
    Failed(String),
    StepBudget,
    TimeBudget,
}

impl Halt {
    /// Process exit code: 0 done, 1 failed, 3 out of budget (2 is reserved for a user stop, slice V3).
    pub fn exit_code(&self) -> i32 {
        match self {
            Halt::Done(_) => 0,
            Halt::Failed(_) => 1,
            Halt::StepBudget | Halt::TimeBudget => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// A screenshot was taken for this step. The bytes are not serialised; observers save them if they want them.
    Captured {
        step: u32,
        #[serde(skip)]
        jpeg: Vec<u8>,
    },
    /// The model's action was valid and has been carried out (or, for done and fail, noted).
    Acted {
        step: u32,
        action: Action,
    },
    /// The reply was unusable; the message goes back to the model.
    Invalid {
        step: u32,
        reply: String,
        problem: String,
    },
    Halted {
        step: u32,
        halt: Halt,
    },
}

pub struct Outcome {
    pub halt: Halt,
    pub steps: u32,
}

fn finish(step: u32, halt: Halt, observe: &mut dyn FnMut(&Event)) -> Outcome {
    observe(&Event::Halted {
        step,
        halt: halt.clone(),
    });
    Outcome { halt, steps: step }
}

pub async fn run<C: Computer, P: Provider>(
    computer: &mut C,
    provider: &P,
    task: &str,
    budget: Budget,
    mut observe: impl FnMut(&Event),
) -> Outcome {
    let start = Instant::now();
    let mut turns: Vec<Turn> = Vec::new();
    let mut invalid = 0;
    let mut step = 0;
    loop {
        if step >= budget.max_steps {
            return finish(step, Halt::StepBudget, &mut observe);
        }
        if start.elapsed() >= budget.max_time {
            return finish(step, Halt::TimeBudget, &mut observe);
        }
        step += 1;
        let frame = match computer.capture().await {
            Ok(f) => f,
            Err(e) => {
                return finish(
                    step,
                    Halt::Failed(format!("screen capture failed: {e}")),
                    &mut observe,
                )
            }
        };
        let scale = Scale {
            frame_w: frame.width,
            frame_h: frame.height,
            screen_w: frame.screen_width,
            screen_h: frame.screen_height,
        };
        observe(&Event::Captured {
            step,
            jpeg: frame.jpeg.clone(),
        });
        turns.push(Turn {
            image: Some(frame.jpeg),
            text: observation_text(step, frame.width, frame.height, !turns.is_empty()),
            reply: None,
        });

        let remaining = budget.max_time.saturating_sub(start.elapsed());
        let decided =
            match tokio::time::timeout(remaining, provider.decide(&messages(task, &turns))).await {
                Ok(r) => r,
                Err(_) => return finish(step, Halt::TimeBudget, &mut observe),
            };
        let (action, reply) = match decided {
            Ok(a) => {
                let text = serde_json::to_string(&a).unwrap_or_default();
                (a, text)
            }
            Err(ProviderError::BadReply(text)) => {
                invalid += 1;
                observe(&Event::Invalid {
                    step,
                    reply: text.clone(),
                    problem: "the reply held no valid action".into(),
                });
                if invalid > MAX_INVALID {
                    return finish(
                        step,
                        Halt::Failed("the model kept sending invalid actions".into()),
                        &mut observe,
                    );
                }
                retry_turn(
                    &mut turns,
                    text,
                    "That reply was not a valid action. Reply with exactly one JSON action object."
                        .into(),
                );
                continue;
            }
            Err(e) => return finish(step, Halt::Failed(e.to_string()), &mut observe),
        };
        let resolved = action.resolve(&scale);
        match resolved {
            Err(problem) => {
                invalid += 1;
                observe(&Event::Invalid {
                    step,
                    reply: reply.clone(),
                    problem: problem.to_string(),
                });
                if invalid > MAX_INVALID {
                    return finish(
                        step,
                        Halt::Failed("the model kept sending invalid actions".into()),
                        &mut observe,
                    );
                }
                retry_turn(
                    &mut turns,
                    reply,
                    format!("Invalid action: {problem}. Try again."),
                );
            }
            Ok(resolved) => {
                invalid = 0;
                observe(&Event::Acted { step, action });
                match resolved {
                    Step::Done(summary) => return finish(step, Halt::Done(summary), &mut observe),
                    Step::Fail(reason) => return finish(step, Halt::Failed(reason), &mut observe),
                    Step::Wait(d) => tokio::time::sleep(d).await,
                    Step::Input(input) => {
                        if let Err(e) = computer.perform(&input).await {
                            return finish(
                                step,
                                Halt::Failed(format!("input failed: {e}")),
                                &mut observe,
                            );
                        }
                    }
                }
                if let Some(t) = turns.last_mut() {
                    t.reply = Some(reply);
                }
            }
        }
    }
}

struct Turn {
    image: Option<Vec<u8>>,
    text: String,
    reply: Option<String>,
}

/// An unusable reply does not consume a step's screenshot: the same turn is asked again with the complaint.
fn retry_turn(turns: &mut Vec<Turn>, reply: String, complaint: String) {
    if let Some(t) = turns.last_mut() {
        t.reply = Some(reply);
        let image = t.image.take();
        turns.push(Turn {
            image,
            text: complaint,
            reply: None,
        });
    }
}

fn observation_text(step: u32, w: u32, h: u32, follow_up: bool) -> String {
    if follow_up {
        format!("Step {step}: screenshot {w}x{h} after your last action.")
    } else {
        format!("Screenshot {w}x{h}.")
    }
}

/// The task always comes first and is never trimmed; only screenshots older than [`FRAMES_KEPT`] are dropped.
fn messages(task: &str, turns: &[Turn]) -> Vec<Message> {
    let mut out = vec![Message {
        role: Role::User,
        parts: vec![Part::Text(format!("Task: {task}"))],
    }];
    let first_with_image = turns.len().saturating_sub(FRAMES_KEPT);
    for (i, t) in turns.iter().enumerate() {
        let mut parts = vec![Part::Text(t.text.clone())];
        match &t.image {
            Some(jpeg) if i >= first_with_image => parts.push(Part::Image(jpeg.clone())),
            Some(_) => parts.push(Part::Text("(earlier screenshot omitted)".into())),
            None => {}
        }
        out.push(Message {
            role: Role::User,
            parts,
        });
        if let Some(r) = &t.reply {
            out.push(Message {
                role: Role::Assistant,
                parts: vec![Part::Text(r.clone())],
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;
    use crate::computer::{ComputerError, Frame, InputAction, MouseButton};

    struct FakeComputer {
        performed: Vec<InputAction>,
    }

    impl Computer for FakeComputer {
        async fn capture(&mut self) -> Result<Frame, ComputerError> {
            Ok(Frame {
                jpeg: vec![self.performed.len() as u8],
                width: 100,
                height: 50,
                screen_width: 200,
                screen_height: 100,
            })
        }
        async fn perform(&mut self, action: &InputAction) -> Result<(), ComputerError> {
            self.performed.push(action.clone());
            Ok(())
        }
    }

    /// Replays scripted answers and records what it was asked.
    struct Scripted {
        answers: RefCell<VecDeque<Result<Action, ProviderError>>>,
        seen: RefCell<Vec<Vec<Message>>>,
        delay: Duration,
    }

    impl Scripted {
        fn new(answers: Vec<Result<Action, ProviderError>>) -> Self {
            Self {
                answers: RefCell::new(answers.into()),
                seen: RefCell::default(),
                delay: Duration::ZERO,
            }
        }
    }

    impl Provider for Scripted {
        async fn decide(&self, messages: &[Message]) -> Result<Action, ProviderError> {
            self.seen.borrow_mut().push(messages.to_vec());
            tokio::time::sleep(self.delay).await;
            self.answers
                .borrow_mut()
                .pop_front()
                .expect("script ran out")
        }
    }

    fn click(x: u32, y: u32) -> Action {
        Action::Click {
            x,
            y,
            button: MouseButton::Left,
            double: false,
        }
    }
    fn done() -> Action {
        Action::Done {
            summary: "finished".into(),
        }
    }
    fn bad() -> Result<Action, ProviderError> {
        Err(ProviderError::BadReply("nonsense".into()))
    }
    fn budget() -> Budget {
        Budget {
            max_steps: 10,
            max_time: Duration::from_secs(5),
        }
    }

    async fn go(provider: &Scripted, budget: Budget) -> (Outcome, FakeComputer, Vec<Event>) {
        let mut computer = FakeComputer { performed: vec![] };
        let mut events = vec![];
        let out = run(&mut computer, provider, "do it", budget, |e| {
            events.push(e.clone())
        })
        .await;
        (out, computer, events)
    }

    #[tokio::test]
    async fn clicks_then_finishes_with_scaled_input() {
        let p = Scripted::new(vec![Ok(click(50, 25)), Ok(done())]);
        let (out, computer, events) = go(&p, budget()).await;
        assert_eq!(out.halt, Halt::Done("finished".into()));
        assert_eq!((out.steps, out.halt.exit_code()), (2, 0));
        assert_eq!(
            computer.performed,
            vec![InputAction::Click {
                x: 100,
                y: 50,
                button: MouseButton::Left,
                count: 1
            }]
        );
        assert!(matches!(events.last(), Some(Event::Halted { step: 2, .. })));
        let frames: Vec<_> = events
            .iter()
            .filter_map(|e| {
                if let Event::Captured { step, jpeg } = e {
                    Some((*step, jpeg.clone()))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(frames, vec![(1, vec![0]), (2, vec![1])]);
    }

    #[tokio::test]
    async fn model_fail_is_exit_1() {
        let p = Scripted::new(vec![Ok(Action::Fail {
            reason: "no calculator".into(),
        })]);
        let (out, _, _) = go(&p, budget()).await;
        assert_eq!(out.halt, Halt::Failed("no calculator".into()));
        assert_eq!(out.halt.exit_code(), 1);
    }

    #[tokio::test]
    async fn step_budget_halts_with_exit_3() {
        let p = Scripted::new(vec![Ok(click(1, 1)), Ok(click(2, 2)), Ok(click(3, 3))]);
        let (out, computer, _) = go(
            &p,
            Budget {
                max_steps: 2,
                ..budget()
            },
        )
        .await;
        assert_eq!(out.halt, Halt::StepBudget);
        assert_eq!((out.halt.exit_code(), computer.performed.len()), (3, 2));
    }

    #[tokio::test]
    async fn time_budget_halts_even_while_the_model_is_thinking() {
        let mut p = Scripted::new(vec![Ok(done())]);
        p.delay = Duration::from_secs(5);
        let (out, computer, _) = go(
            &p,
            Budget {
                max_time: Duration::from_millis(50),
                ..budget()
            },
        )
        .await;
        assert_eq!(out.halt, Halt::TimeBudget);
        assert!(computer.performed.is_empty());
    }

    #[tokio::test]
    async fn invalid_actions_are_shown_back_and_recover() {
        let p = Scripted::new(vec![Ok(click(500, 5)), bad(), Ok(done())]);
        let (out, computer, events) = go(&p, budget()).await;
        assert_eq!(out.halt, Halt::Done("finished".into()));
        assert!(computer.performed.is_empty());
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Event::Invalid { .. }))
                .count(),
            2
        );
        let last = p.seen.borrow().last().unwrap().clone();
        let complaint = format!("{last:?}");
        assert!(
            complaint.contains("not a valid action")
                && complaint.contains("outside the screenshot"),
            "{complaint}"
        );
    }

    #[tokio::test]
    async fn three_invalid_replies_in_a_row_fail() {
        let p = Scripted::new(vec![bad(), bad(), bad()]);
        let (out, _, _) = go(&p, budget()).await;
        assert!(matches!(out.halt, Halt::Failed(_)));
        assert_eq!(out.halt.exit_code(), 1);
    }

    #[tokio::test]
    async fn a_valid_action_resets_the_invalid_count() {
        let p = Scripted::new(vec![
            bad(),
            bad(),
            Ok(click(1, 1)),
            bad(),
            bad(),
            Ok(done()),
        ]);
        let (out, _, _) = go(&p, budget()).await;
        assert_eq!(out.halt, Halt::Done("finished".into()));
    }

    #[tokio::test]
    async fn provider_errors_fail_with_the_reason() {
        let p = Scripted::new(vec![Err(ProviderError::Unavailable("network down".into()))]);
        let (out, _, _) = go(&p, budget()).await;
        assert!(
            matches!(&out.halt, Halt::Failed(m) if m.contains("network down")),
            "{:?}",
            out.halt
        );
    }

    #[tokio::test]
    async fn history_drops_old_screenshots_but_never_the_task() {
        let p = Scripted::new(
            (0..6)
                .map(|i| Ok(click(i, 1)))
                .chain([Ok(done())])
                .collect(),
        );
        go(&p, budget()).await;
        let last = p.seen.borrow().last().unwrap().clone();
        let images = last
            .iter()
            .flat_map(|m| &m.parts)
            .filter(|p| matches!(p, Part::Image(_)))
            .count();
        assert_eq!(images, FRAMES_KEPT);
        assert_eq!(last[0].parts, vec![Part::Text("Task: do it".into())]);
    }
}
