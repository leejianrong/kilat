// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The observe, decide, act loop (ADR-0004). It ends in exactly one [`Halt`] and reports every step to an observer.

use std::collections::VecDeque;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::action::{Action, ActionError, Proposal, Risk, Step};
use crate::computer::{Computer, ComputerError, Frame, InputAction};
use crate::geometry::Scale;
use crate::perceive::{element_action, render, render_map, Element, Perceiver, Raw};
use crate::policy::{gate, Gate};
use crate::provider::{Message, Part, Price, Provider, ProviderError, Role, UsageMeter, Verdict};

/// Consecutive unusable replies tolerated before giving up. Each one is shown back to the model.
const MAX_INVALID: u32 = 2;
/// The same click, drag or text this many times in a row earns a nudge. Keys and scrolls repeat on purpose (Down five times).
/// Zoom looks that do not use up a step, so a closer look never costs the model its budget.
const MAX_FREE_LOOKS: u32 = 8;
/// Rows of the element list a text-only model sees before it must focus a region.
const MAP_CAP: usize = 80;
const REPEAT_NUDGE: u32 = 3;
const BATCH_STOPPED: &str = "Part of your batch was not run: an action after the first needed a person's answer or was not a plain click, key or text. Look at the screen and continue from there.";
const NUDGE: &str = "You have sent the same action three times and it did not get you further. Try a different target or route.";
/// Screenshots kept in the history sent to the model; older turns keep their text only.
const FRAMES_KEPT: usize = 3;
/// How long the debrief answer may take.
const DEBRIEF_TIMEOUT: Duration = Duration::from_secs(90);

/// Side of the grid a model with relative coordinates answers on.
const RELATIVE_GRID: u32 = 1000;

#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub max_steps: u32,
    pub max_time: Duration,
    /// How long a person has to answer a confirmation. No answer counts as denial.
    pub confirm_timeout: Duration,
    /// At most this many actions in any one second; 0 means no limit.
    pub max_actions_per_sec: u32,
    /// The model answers on a 1000x1000 grid over the whole screen (Qwen-VL does) instead of in screenshot pixels.
    pub relative_coords: bool,
    /// Stop once the model calls have cost this many dollars at `price`. Only checked when both are set.
    pub max_cost: Option<f64>,
    pub price: Option<Price>,
    /// After the run ends, ask the model what was unclear or missing (recorded as [`Event::Debrief`]).
    pub debrief: bool,
}

/// What a running task shares with the outside: messages from the person going in, the usage total coming out.
#[derive(Default)]
pub struct Live {
    pub steer: Mutex<Vec<String>>,
    pub meter: UsageMeter,
    /// Lists the screen's elements each step, so the model can act by `id` (ADR-0009).
    pub perceiver: Option<Box<dyn Perceiver>>,
    /// Send no screenshot to the model: it works from the element list alone.
    pub text_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "halt", content = "detail", rename_all = "snake_case")]
pub enum Halt {
    Done(String),
    Failed(String),
    /// The model needs an answer from the person before it can go on.
    Asked(String),
    StepBudget,
    TimeBudget,
    /// The model calls have cost what the person allowed for this task.
    CostBudget,
    /// The user ran `kilat stop`.
    Stopped,
}

impl Halt {
    /// Process exit code: 0 done, 1 failed, 2 stopped by the user, 3 out of budget, 4 waiting for an answer.
    pub fn exit_code(&self) -> i32 {
        match self {
            Halt::Done(_) => 0,
            Halt::Failed(_) => 1,
            Halt::Stopped => 2,
            Halt::Asked(_) => 4,
            Halt::StepBudget | Halt::TimeBudget | Halt::CostBudget => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
        proposal: Proposal,
    },
    /// The action is held until a person answers (or the timeout passes).
    Confirming {
        step: u32,
        intent: String,
        risk: Risk,
        action: Action,
        reason: String,
        /// The side of the square the action's coordinates are on, when the model answers on a relative grid; absent
        /// when they are pixels of the screenshot.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<u32>,
    },
    Answered {
        step: u32,
        allowed: bool,
    },
    /// A message from the person reached the model with this step's screenshot (and stays in its history).
    Steered {
        step: u32,
        text: String,
    },
    /// The model answered: what it said and what the call cost. `reasoning` is whatever else came back with the action.
    Decided {
        step: u32,
        prompt_tokens: u64,
        completion_tokens: u64,
        raw: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
    },
    /// What the model was sent this step, for the record: `decide` is the newest message (the history before it is the earlier
    /// steps' lines), `verify` is the whole safety-check conversation. Screenshots are named `[screenshot]`; the frames are
    /// the step files next to the trace.
    Prompted {
        step: u32,
        call: String,
        text: String,
    },
    /// What perception found on this step's frame: the merged elements as numbered, and the raw OCR and detector boxes.
    Perceived {
        step: u32,
        elements: Vec<Element>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw: Option<Raw>,
    },
    /// The safety checker's answer for a low-risk action: `allow`, `confirm: why` or `error: why`.
    Verified {
        step: u32,
        verdict: String,
    },
    /// The model's own account of the run, asked for after it ended.
    Debrief {
        step: u32,
        text: String,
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

/// Asks a person whether a held action may go ahead.
#[allow(async_fn_in_trait)]
pub trait Confirmer {
    async fn confirm(&self, proposal: &Proposal, reason: &str) -> bool;
}

/// Runs `fut` unless `stop` fires first. Stop is never routed through the model.
async fn or_stop<T>(stop: &Notify, fut: impl Future<Output = T>) -> Option<T> {
    tokio::select! {
        r = fut => Some(r),
        () = stop.notified() => None,
    }
}

/// Delays actions so no more than `max` start in any one second.
struct Limiter {
    max: usize,
    starts: VecDeque<Instant>,
}

impl Limiter {
    fn new(max: u32) -> Self {
        Self {
            max: max as usize,
            starts: VecDeque::new(),
        }
    }

    /// How long to wait before an action may start at `now`; records the start as if it began after that wait.
    fn reserve(&mut self, now: Instant) -> Duration {
        if self.max == 0 {
            return Duration::ZERO;
        }
        while self
            .starts
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1))
        {
            self.starts.pop_front();
        }
        let wait = if self.starts.len() >= self.max {
            Duration::from_secs(1)
                .saturating_sub(now.duration_since(self.starts[self.starts.len() - self.max]))
        } else {
            Duration::ZERO
        };
        self.starts.push_back(now + wait);
        wait
    }
}

pub async fn run<C: Computer, P: Provider, F: Confirmer>(
    computer: &mut C,
    provider: &P,
    confirmer: &F,
    stop: &Notify,
    task: &str,
    budget: Budget,
    observe: impl FnMut(&Event),
) -> Outcome {
    run_steered(
        computer,
        provider,
        confirmer,
        stop,
        &Live::default(),
        task,
        budget,
        observe,
    )
    .await
}

/// `run`, plus a queue of messages from the person: whatever is in `live.steer` at the start of a step goes to the model with
/// that step's screenshot, so a correction lands on the next request instead of waiting for the task to end.
#[allow(clippy::too_many_arguments)]
pub async fn run_steered<C: Computer, P: Provider, F: Confirmer>(
    computer: &mut C,
    provider: &P,
    confirmer: &F,
    stop: &Notify,
    live: &Live,
    task: &str,
    budget: Budget,
    mut observe: impl FnMut(&Event),
) -> Outcome {
    if !budget.debrief {
        return steer_loop(
            computer, provider, confirmer, stop, live, task, budget, observe,
        )
        .await;
    }
    // Hold back the final event until the model has been asked how it went, so a reader of the events sees it first.
    let (mut halted, mut actions, mut last_frame) = (None, Vec::new(), None);
    let out = steer_loop(
        computer,
        provider,
        confirmer,
        stop,
        live,
        task,
        budget,
        |e| {
            match e {
                Event::Halted { .. } => return halted = Some(e.clone()),
                Event::Acted { step, proposal } => actions.push(format!(
                    "{step}. {} {}",
                    proposal.intent,
                    serde_json::to_string(&proposal.action).unwrap_or_default()
                )),
                Event::Captured { jpeg, .. } => last_frame = Some(jpeg.clone()),
                _ => {}
            }
            observe(e);
        },
    )
    .await;
    if out.halt != Halt::Stopped {
        let ask = debrief_messages(task, &out.halt, &actions, last_frame);
        if let Ok(Ok(text)) = tokio::time::timeout(DEBRIEF_TIMEOUT, provider.debrief(&ask)).await {
            observe(&Event::Debrief {
                step: out.steps,
                text,
            });
        }
    }
    observe(&halted.expect("a run always ends with a Halted event"));
    out
}

fn debrief_messages(
    task: &str,
    halt: &Halt,
    actions: &[String],
    last_frame: Option<Vec<u8>>,
) -> Vec<Message> {
    let ended = match halt {
        Halt::Done(s) => format!("you said the task was done: {s}"),
        Halt::Failed(why) => format!("you stopped: {why}"),
        Halt::Asked(q) => format!("you asked the person: {q}"),
        Halt::StepBudget => "you ran out of steps".to_owned(),
        Halt::TimeBudget => "you ran out of time".to_owned(),
        Halt::CostBudget => "you hit the cost limit".to_owned(),
        Halt::Stopped => "you were stopped".to_owned(),
    };
    let mut parts = vec![Part::Text(format!(
        "The task was: {task}\nYour run ended: {ended}.\nYour actions:\n{}\n\nThe last screenshot is attached. Answer briefly:\n\
1. Do you think the task is complete? What makes you sure?\n\
2. What was unclear or confusing (the task, the screen, the tools you were given)?\n\
3. What information or ability did you want and not have?\n\
4. What, if anything, made you slow or repeat yourself?",
        actions.join("\n")
    ))];
    parts.extend(last_frame.map(Part::Image));
    vec![Message {
        role: Role::User,
        parts,
    }]
}

#[allow(clippy::too_many_arguments)]
async fn steer_loop<C: Computer, P: Provider, F: Confirmer>(
    computer: &mut C,
    provider: &P,
    confirmer: &F,
    stop: &Notify,
    live: &Live,
    task: &str,
    budget: Budget,
    mut observe: impl FnMut(&Event),
) -> Outcome {
    let start = Instant::now();
    let mut turns: Vec<Turn> = Vec::new();
    let mut invalid = 0;
    let mut step = 0;
    // the screen as it was when the last input went out, to say what that input changed
    let mut before_act: Option<Vec<u8>> = None;
    // the last clicked, dragged or typed action and how many times in a row it was sent
    let mut same: (Option<Action>, u32) = (None, 0);
    let mut nudge: Option<&'static str> = None;
    // a zoom asked for last step: the box to show enlarged now, and how many looks have not cost a step
    let mut zoom_next: Option<[u32; 4]> = None;
    let mut free_looks = 0u32;
    // a focus asked for last step: the one region the next element list shows
    let mut focus_next: Option<String> = None;
    // the elements listed at this step (ids are numbered across the whole session and valid for one observation)
    let mut elements: Vec<Element> = Vec::new();
    let mut next_id = 0u32;
    let mut last_shown: Option<Vec<u8>>;
    let mut limiter = Limiter::new(budget.max_actions_per_sec);
    loop {
        if step >= budget.max_steps + free_looks {
            last_look(computer, step, &mut observe).await;
            return finish(step, Halt::StepBudget, &mut observe);
        }
        if start.elapsed() >= budget.max_time {
            return finish(step, Halt::TimeBudget, &mut observe);
        }
        if let (Some(max), Some(price)) = (budget.max_cost, budget.price) {
            if price.cost(&live.meter.snapshot()) >= max {
                return finish(step, Halt::CostBudget, &mut observe);
            }
        }
        step += 1;
        let captured = match or_stop(stop, capture_settled(computer, before_act.is_some())).await {
            Some(r) => r,
            None => return finish(step, Halt::Stopped, &mut observe),
        };
        let frame = match captured {
            Ok(f) => f,
            Err(e) => {
                return finish(
                    step,
                    Halt::Failed(format!("screen capture failed: {e}")),
                    &mut observe,
                )
            }
        };
        let (grid_w, grid_h) = if budget.relative_coords {
            (RELATIVE_GRID, RELATIVE_GRID)
        } else {
            (frame.width, frame.height)
        };
        let scale = Scale {
            frame_w: grid_w,
            frame_h: grid_h,
            screen_w: frame.screen_width,
            screen_h: frame.screen_height,
        };
        // a zoom shows one enlarged box; what is saved and sent is that view, so the coordinates that follow match it
        let (shown, view) = match zoom_next
            .take()
            .and_then(|[x, y, w, h]| crate::zoom::crop(&frame.jpeg, x, y, w, h))
        {
            Some((jpeg, view)) => (jpeg, Some(view)),
            None => (frame.jpeg.clone(), None),
        };
        observe(&Event::Captured {
            step,
            jpeg: shown.clone(),
        });
        let mut text = observation_text(
            step,
            frame.width,
            frame.height,
            !turns.is_empty(),
            budget.relative_coords,
            live.text_only,
        );
        if let Some(v) = &view {
            text.push('\n');
            text.push_str(&v.describe());
        }
        if let Some(before) = before_act.take() {
            if let Some(change) = crate::diff::compare(&before, &frame.jpeg) {
                text.push('\n');
                text.push_str(&crate::diff::describe(change, frame.width, frame.height));
            }
        }
        if let Some(n) = nudge.take() {
            text.push('\n');
            text.push_str(n);
        }
        for said in std::mem::take(&mut *live.steer.lock().expect("steer queue")) {
            text.push_str(&format!("\nThe user says: {said}"));
            observe(&Event::Steered { step, text: said });
        }
        let mut listing = None;
        if let Some(p) = &live.perceiver {
            let raw;
            (elements, raw) = p.observe_raw(&frame);
            for e in &mut elements {
                next_id += 1;
                e.id = next_id;
            }
            observe(&Event::Perceived {
                step,
                elements: elements.clone(),
                raw,
            });
            let focus = focus_next.take().filter(|f| f != "all");
            listing = Some(if live.text_only {
                render_map(
                    &elements,
                    frame.width,
                    frame.height,
                    MAP_CAP,
                    focus.as_deref(),
                )
            } else {
                render(&elements, false)
            });
        }
        last_shown = Some(shown.clone());
        turns.push(Turn {
            image: (!live.text_only).then_some(shown),
            text,
            reply: None,
            listing,
        });

        let remaining = budget.max_time.saturating_sub(start.elapsed());
        let history = messages(task, &turns);
        let spent = live.meter.snapshot();
        observe(&Event::Prompted {
            step,
            call: "decide".into(),
            text: sent(&history[history.len() - 1..]),
        });
        let thinking = tokio::time::timeout(remaining, provider.decide(&history));
        let decided = match or_stop(stop, thinking).await {
            None => return finish(step, Halt::Stopped, &mut observe),
            Some(Err(_)) => return finish(step, Halt::TimeBudget, &mut observe),
            Some(Ok(r)) => r,
        };
        let (proposal, reply, then) = match decided {
            Ok(d) => {
                let now = live.meter.snapshot();
                // the reply as the model wrote it goes back into its history, so a `plan` note survives when old screenshots drop
                let text = d.raw.clone();
                observe(&Event::Decided {
                    step,
                    prompt_tokens: now.prompt_tokens - spent.prompt_tokens,
                    completion_tokens: now.completion_tokens - spent.completion_tokens,
                    raw: d.raw,
                    reasoning: d.reasoning,
                });
                (d.proposal, text, d.then)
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
                let complaint = format!(
                    "That reply was not a valid action ({}). Reply with exactly one JSON object: intent, risk (none, low, \
                     destructive, sending or spending) and action (click, drag, scroll, type, key, wait, done, fail or ask) \
                     with that action's fields.",
                    why(&text)
                );
                retry_turn(&mut turns, text, complaint);
                continue;
            }
            Err(e) => return finish(step, Halt::Failed(e.to_string()), &mut observe),
        };
        let mut proposal = proposal;
        let mut before_click: Option<InputAction> = None;
        let resolved = match (&view, &proposal.action) {
            (_, Action::Zoom { .. }) if budget.relative_coords || live.text_only => {
                Err(ActionError::NoZoom)
            }
            (_, Action::Focus { .. }) if !live.text_only => Err(ActionError::NoFocus),
            _ if proposal.id.is_some() => {
                target(&mut proposal, &elements, &scale).map(|(step, pre)| {
                    before_click = pre;
                    step
                })
            }
            (Some(v), a) => v.to_frame(a).and_then(|a| a.resolve(&scale)),
            (None, a) => a.resolve(&scale),
        };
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
                let held =
                    match hold_reason(provider, stop, task, &turns, &proposal, step, &mut observe)
                        .await
                    {
                        Ok(h) => h,
                        Err(()) => return finish(step, Halt::Stopped, &mut observe),
                    };
                if let Some(reason) = held {
                    observe(&Event::Confirming {
                        step,
                        intent: proposal.intent.clone(),
                        risk: proposal.risk,
                        action: proposal.action.clone(),
                        reason: reason.clone(),
                        grid: budget.relative_coords.then_some(RELATIVE_GRID),
                    });
                    let asked = confirmer.confirm(&proposal, &reason);
                    let Some(answer) =
                        or_stop(stop, tokio::time::timeout(budget.confirm_timeout, asked)).await
                    else {
                        return finish(step, Halt::Stopped, &mut observe);
                    };
                    let allowed = answer.unwrap_or(false);
                    observe(&Event::Answered { step, allowed });
                    if !allowed {
                        retry_turn(
                            &mut turns,
                            reply,
                            "The user did not allow that action. Do not repeat it; pick another way or use fail."
                                .into(),
                        );
                        continue;
                    }
                }
                same = repeated(same, &proposal.action);
                if same.1 >= REPEAT_NUDGE {
                    nudge = Some(NUDGE);
                }
                observe(&Event::Acted { step, proposal });
                let mut performed = false;
                match resolved {
                    Step::Done(summary) => {
                        last_look(computer, step, &mut observe).await;
                        return finish(step, Halt::Done(summary), &mut observe);
                    }
                    Step::Fail(reason) => return finish(step, Halt::Failed(reason), &mut observe),
                    Step::Ask(question) => {
                        last_look(computer, step, &mut observe).await;
                        return finish(step, Halt::Asked(question), &mut observe);
                    }
                    Step::Focus(region) => {
                        focus_next = Some(region);
                        free_looks = (free_looks + 1).min(MAX_FREE_LOOKS);
                    }
                    Step::Zoom(rect) => {
                        zoom_next = Some(rect);
                        free_looks = (free_looks + 1).min(MAX_FREE_LOOKS);
                    }
                    Step::Wait(d) => {
                        if or_stop(stop, tokio::time::sleep(d)).await.is_none() {
                            return finish(step, Halt::Stopped, &mut observe);
                        }
                    }
                    Step::Input(input) => {
                        performed = true;
                        let pause = limiter.reserve(Instant::now());
                        if or_stop(stop, tokio::time::sleep(pause)).await.is_none() {
                            return finish(step, Halt::Stopped, &mut observe);
                        }
                        before_act = last_shown.clone();
                        if let Some(click) = &before_click {
                            let _ = computer.perform(click).await;
                        }
                        if let Err(e) = computer.perform(&input).await {
                            return finish(
                                step,
                                Halt::Failed(format!("input failed: {e}")),
                                &mut observe,
                            );
                        }
                    }
                }
                // The rest of a batch: each action is checked on its own, and the first that cannot run as it stands
                // (not a plain input, or it needs a person's answer) ends the batch.
                for extra in then.iter().take_while(|_| performed) {
                    let mut extra = extra.clone();
                    let resolved = match extra.id {
                        Some(_) => target(&mut extra, &elements, &scale),
                        None => extra.action.resolve(&scale).map(|s| (s, None)),
                    };
                    let (input, click_first) = match resolved {
                        Ok((Step::Input(input), pre)) => (input, pre),
                        _ => {
                            nudge = Some(BATCH_STOPPED);
                            break;
                        }
                    };
                    match hold_reason(provider, stop, task, &turns, &extra, step, &mut observe)
                        .await
                    {
                        Err(()) => return finish(step, Halt::Stopped, &mut observe),
                        Ok(Some(_)) => {
                            nudge = Some(BATCH_STOPPED);
                            break;
                        }
                        Ok(None) => {}
                    }
                    let pause = limiter.reserve(Instant::now());
                    if or_stop(stop, tokio::time::sleep(pause)).await.is_none() {
                        return finish(step, Halt::Stopped, &mut observe);
                    }
                    if let Some(click) = &click_first {
                        let _ = computer.perform(click).await;
                    }
                    if let Err(e) = computer.perform(&input).await {
                        return finish(
                            step,
                            Halt::Failed(format!("input failed: {e}")),
                            &mut observe,
                        );
                    }
                    observe(&Event::Acted {
                        step,
                        proposal: extra,
                    });
                }
                if let Some(t) = turns.last_mut() {
                    t.reply = Some(reply);
                }
            }
        }
    }
}

/// Why a person must answer before this action runs, or `None` to go ahead: the risk class, or the safety check's verdict for
/// low-risk actions. `Err(())` means the run was stopped while the check was pending.
async fn hold_reason<P: Provider>(
    provider: &P,
    stop: &Notify,
    task: &str,
    turns: &[Turn],
    proposal: &Proposal,
    step: u32,
    observe: &mut impl FnMut(&Event),
) -> Result<Option<String>, ()> {
    Ok(match gate(proposal) {
        Gate::Allow => None,
        Gate::Confirm => Some(format!("the model marked this {:?}", proposal.risk).to_lowercase()),
        Gate::Verify => {
            let ask = verifier_messages(task, turns, proposal);
            observe(&Event::Prompted {
                step,
                call: "verify".into(),
                text: sent(&ask),
            });
            let Some(verdict) = or_stop(stop, provider.verify(&ask)).await else {
                return Err(());
            };
            let said = match &verdict {
                Ok(Verdict::Allow) => "allow".to_owned(),
                Ok(Verdict::Confirm(why)) => format!("confirm: {why}"),
                Err(e) => format!("error: {e}"),
            };
            observe(&Event::Verified {
                step,
                verdict: said,
            });
            match verdict {
                Ok(Verdict::Allow) => None,
                Ok(Verdict::Confirm(why)) => Some(format!("the safety check says: {why}")),
                // A checker that cannot answer must not become a free pass.
                Err(e) => Some(format!("the safety check failed: {e}")),
            }
        }
    })
}

/// One more screenshot after the last action, saved as the next step's frame, so the trace shows the state the run ended in.
async fn last_look<C: Computer>(computer: &mut C, step: u32, observe: &mut impl FnMut(&Event)) {
    if let Ok(frame) = computer.capture().await {
        observe(&Event::Captured {
            step: step + 1,
            jpeg: frame.jpeg,
        });
    }
}

/// After an input the screen may still be moving (a menu sliding in, a page loading): capture again until two frames agree,
/// for at most about a second. Frames the diff cannot read (the fake screens in tests) count as settled.
async fn capture_settled<C: Computer>(
    computer: &mut C,
    after_input: bool,
) -> Result<Frame, ComputerError> {
    let mut frame = computer.capture().await?;
    if !after_input {
        return Ok(frame);
    }
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let next = computer.capture().await?;
        let still = !matches!(crate::diff::compare(&frame.jpeg, &next.jpeg), Some(Some(_)));
        frame = next;
        if still {
            break;
        }
    }
    Ok(frame)
}

struct Turn {
    image: Option<Vec<u8>>,
    text: String,
    reply: Option<String>,
    /// The element list for this observation. Only the newest turn's list is sent: older ids are dead.
    listing: Option<String>,
}

/// Fills in an element's centre for a proposal that names an `id`, and the click that must come first when typing.
fn target(
    p: &mut Proposal,
    elements: &[Element],
    scale: &Scale,
) -> Result<(Step, Option<InputAction>), ActionError> {
    let (action, pre) = element_action(elements, p.id.unwrap_or(0), &p.action)?;
    p.action = action;
    let pre = match pre.map(|c| c.resolve(scale)) {
        Some(Ok(Step::Input(i))) => Some(i),
        Some(Err(e)) => return Err(e),
        _ => None,
    };
    Ok((p.action.resolve(scale)?, pre))
}

fn verifier_messages(task: &str, turns: &[Turn], proposal: &Proposal) -> Vec<Message> {
    let mut parts = vec![Part::Text(format!(
        "Task: {task}\nProposed action: {}",
        serde_json::to_string(proposal).unwrap_or_default()
    ))];
    if let Some(jpeg) = turns.last().and_then(|t| t.image.clone()) {
        parts.push(Part::Image(jpeg));
    }
    if let Some(list) = turns.last().and_then(|t| t.listing.clone()) {
        parts.push(Part::Text(list));
    }
    vec![Message {
        role: Role::User,
        parts,
    }]
}

/// An unusable reply does not consume a step's screenshot: the same turn is asked again with the complaint.
fn retry_turn(turns: &mut Vec<Turn>, reply: String, complaint: String) {
    if let Some(t) = turns.last_mut() {
        t.reply = Some(reply);
        let (image, listing) = (t.image.take(), t.listing.take());
        turns.push(Turn {
            image,
            text: complaint,
            reply: None,
            listing,
        });
    }
}

fn observation_text(
    step: u32,
    w: u32,
    h: u32,
    follow_up: bool,
    relative: bool,
    text_only: bool,
) -> String {
    if text_only {
        let lead = if follow_up {
            format!("Step {step}: the screen")
        } else {
            "The screen".to_owned()
        };
        return format!("{lead} ({w}x{h}). There is no screenshot; the element list is your view.");
    }
    let (shot, hint) = if relative {
        let max = RELATIVE_GRID - 1;
        (
            "screenshot".to_owned(),
            format!(" Give coordinates on a {RELATIVE_GRID}x{RELATIVE_GRID} grid over it: (0, 0) top-left, ({max}, {max}) bottom-right."),
        )
    } else {
        (format!("screenshot {w}x{h}"), String::new())
    };
    if follow_up {
        format!("Step {step}: {shot} after your last action.{hint}")
    } else {
        format!("Screenshot{}.{hint}", &shot["screenshot".len()..])
    }
}

/// Counts how many times in a row `action` was sent, when it is one that should not need repeating.
fn repeated(last: (Option<Action>, u32), action: &Action) -> (Option<Action>, u32) {
    if !matches!(
        action,
        Action::Click { .. } | Action::Drag { .. } | Action::Type { .. }
    ) {
        return (None, 0);
    }
    match last {
        (Some(a), n) if &a == action => (Some(a), n + 1),
        _ => (Some(action.clone()), 1),
    }
}

/// What was wrong with an unusable reply: the parser's own words (they name the missing field or the valid choices), not the
/// reply itself.
fn why(bad_reply: &str) -> &str {
    let cut = bad_reply.find(": {").unwrap_or(bad_reply.len().min(160));
    &bad_reply[..bad_reply.floor_char_boundary(cut)]
}

/// The messages as plain text for the trace: one `role: text` line each, images as `[screenshot]`.
fn sent(messages: &[Message]) -> String {
    let line = |m: &Message| {
        let parts: Vec<&str> = m
            .parts
            .iter()
            .map(|p| match p {
                Part::Text(t) => t.as_str(),
                Part::Image(_) => "[screenshot]",
            })
            .collect();
        format!("{:?}: {}", m.role, parts.join(" "))
    };
    messages.iter().map(line).collect::<Vec<_>>().join("\n")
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
        if let (Some(list), true) = (&t.listing, i + 1 == turns.len()) {
            parts[0] = Part::Text(format!("{}\n{list}", t.text));
        }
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
    use crate::action::Action;
    use crate::computer::{ComputerError, Frame, InputAction, MouseButton};
    use crate::provider::Decided;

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
        answers: RefCell<VecDeque<Result<Proposal, ProviderError>>>,
        verdicts: RefCell<VecDeque<Result<Verdict, ProviderError>>>,
        seen: RefCell<Vec<Vec<Message>>>,
        verified: RefCell<Vec<Vec<Message>>>,
        then: RefCell<Vec<Proposal>>,
        delay: Duration,
    }

    impl Scripted {
        fn new(answers: Vec<Result<Proposal, ProviderError>>) -> Self {
            Self {
                answers: RefCell::new(answers.into()),
                verdicts: RefCell::default(),
                seen: RefCell::default(),
                verified: RefCell::default(),
                then: RefCell::default(),
                delay: Duration::ZERO,
            }
        }
        fn with_then(self, t: Vec<Proposal>) -> Self {
            *self.then.borrow_mut() = t;
            self
        }
        fn with_verdicts(self, v: Vec<Result<Verdict, ProviderError>>) -> Self {
            *self.verdicts.borrow_mut() = v.into();
            self
        }
    }

    impl Provider for Scripted {
        async fn decide(&self, messages: &[Message]) -> Result<Decided, ProviderError> {
            self.seen.borrow_mut().push(messages.to_vec());
            tokio::time::sleep(self.delay).await;
            let proposal = self
                .answers
                .borrow_mut()
                .pop_front()
                .expect("script ran out")?;
            Ok(Decided {
                then: std::mem::take(&mut *self.then.borrow_mut()),
                raw: serde_json::to_string(&proposal).unwrap(),
                reasoning: Some("because".into()),
                proposal,
            })
        }
        async fn debrief(&self, messages: &[Message]) -> Result<String, ProviderError> {
            let asked = messages[0].parts.iter().any(|p| {
                matches!(p, Part::Text(t) if t.contains("1. because"))
                    && matches!(messages[0].parts.last(), Some(Part::Image(_)))
            });
            Ok(format!(
                "it was fine (asked with actions and a frame: {asked})"
            ))
        }
        async fn verify(&self, messages: &[Message]) -> Result<Verdict, ProviderError> {
            self.verified.borrow_mut().push(messages.to_vec());
            self.verdicts
                .borrow_mut()
                .pop_front()
                .expect("no verdict scripted")
        }
    }

    /// Answers every confirmation the same way, after `delay`, and counts how often it was asked.
    struct Person {
        allow: bool,
        delay: Duration,
        asked: RefCell<Vec<String>>,
    }

    impl Confirmer for Person {
        async fn confirm(&self, _: &Proposal, reason: &str) -> bool {
            self.asked.borrow_mut().push(reason.to_owned());
            tokio::time::sleep(self.delay).await;
            self.allow
        }
    }

    fn person(allow: bool) -> Person {
        Person {
            allow,
            delay: Duration::ZERO,
            asked: RefCell::default(),
        }
    }

    fn prop(risk: Risk, action: Action) -> Proposal {
        Proposal {
            id: None,
            intent: "because".into(),
            risk,
            action,
        }
    }
    fn click(x: u32, y: u32) -> Proposal {
        prop(
            Risk::None,
            Action::Click {
                x,
                y,
                button: MouseButton::Left,
                double: false,
            },
        )
    }
    fn done() -> Proposal {
        prop(
            Risk::None,
            Action::Done {
                summary: "finished".into(),
            },
        )
    }
    fn bad() -> Result<Proposal, ProviderError> {
        Err(ProviderError::BadReply("nonsense".into()))
    }
    fn budget() -> Budget {
        Budget {
            max_steps: 10,
            max_time: Duration::from_secs(5),
            confirm_timeout: Duration::from_millis(100),
            max_actions_per_sec: 0,
            relative_coords: false,
            max_cost: None,
            price: None,
            debrief: false,
        }
    }

    async fn go_with(
        provider: &Scripted,
        who: &Person,
        budget: Budget,
    ) -> (Outcome, FakeComputer, Vec<Event>) {
        go_stopping(provider, who, budget, None).await
    }

    /// Fires the stop signal after `stop_after`, as `kilat stop` would.
    async fn go_stopping(
        provider: &Scripted,
        who: &Person,
        budget: Budget,
        stop_after: Option<Duration>,
    ) -> (Outcome, FakeComputer, Vec<Event>) {
        let mut computer = FakeComputer { performed: vec![] };
        let mut events = vec![];
        let stop = Notify::new();
        let fire = async {
            if let Some(d) = stop_after {
                tokio::time::sleep(d).await;
                stop.notify_one();
            }
        };
        let (out, ()) = tokio::join!(
            run(&mut computer, provider, who, &stop, "do it", budget, |e| {
                events.push(e.clone())
            }),
            fire
        );
        (out, computer, events)
    }

    async fn go(provider: &Scripted, budget: Budget) -> (Outcome, FakeComputer, Vec<Event>) {
        go_with(provider, &person(true), budget).await
    }

    /// A screen that goes from light to dark once an input has gone out, as JPEGs the diff can read.
    struct Darkens {
        inputs: usize,
        last: Option<InputAction>,
    }

    impl Computer for Darkens {
        async fn capture(&mut self) -> Result<Frame, ComputerError> {
            use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};
            let mut jpeg = Vec::new();
            let level = if self.inputs == 0 { 230u8 } else { 20 };
            JpegEncoder::new(&mut jpeg)
                .encode(&[level; 64 * 40], 64, 40, ExtendedColorType::L8)
                .unwrap();
            Ok(Frame {
                jpeg,
                width: 64,
                height: 40,
                screen_width: 64,
                screen_height: 40,
            })
        }
        async fn perform(&mut self, a: &InputAction) -> Result<(), ComputerError> {
            self.inputs += 1;
            self.last = Some(a.clone());
            Ok(())
        }
    }

    struct TwoButtons;
    impl Perceiver for TwoButtons {
        fn observe(&self, _: &Frame) -> Vec<Element> {
            let el = |name: &str, x| Element {
                id: 0,
                role: "button".into(),
                name: name.into(),
                state: String::new(),
                region: String::new(),
                bounds: [x, 20, 30, 10],
            };
            vec![el("Open", 10), el("Save", 60)]
        }
    }

    fn by_id(id: u32, action: Action) -> Proposal {
        Proposal {
            id: Some(id),
            ..prop(Risk::None, action)
        }
    }

    async fn go_text_only(p: &Scripted) -> (Outcome, FakeComputer, Vec<Event>) {
        let live = Live {
            perceiver: Some(Box::new(TwoButtons)),
            text_only: true,
            ..Live::default()
        };
        let mut computer = FakeComputer { performed: vec![] };
        let mut events = vec![];
        let out = run_steered(
            &mut computer,
            p,
            &person(true),
            &Notify::new(),
            &live,
            "do it",
            budget(),
            |e| events.push(e.clone()),
        )
        .await;
        (out, computer, events)
    }

    #[tokio::test]
    async fn every_step_records_the_numbered_elements_it_was_given() {
        let p = Scripted::new(vec![Ok(done())]);
        let (_, _, events) = go_text_only(&p).await;
        let seen: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::Perceived {
                    step,
                    elements,
                    raw,
                } => Some((*step, elements, raw)),
                _ => None,
            })
            .collect();
        assert_eq!(seen.len(), 1);
        let (step, elements, raw) = seen[0];
        assert_eq!(step, 1);
        assert_eq!(
            elements.iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(raw.is_none(), "the fake perceiver has no raw model output");
    }

    #[tokio::test]
    async fn a_model_with_no_image_drives_the_screen_by_element_ids() {
        let click = Action::Click {
            x: 0,
            y: 0,
            button: MouseButton::Left,
            double: false,
        };
        // step 1 lists Open=1 and Save=2; step 2 lists Open=3 and Save=4: ids are never reused
        let p = Scripted::new(vec![
            Ok(by_id(2, click.clone())),
            Ok(by_id(3, Action::Type { text: "hi".into() })),
            Ok(done()),
        ]);
        let (out, computer, _) = go_text_only(&p).await;
        assert_eq!(out.halt, Halt::Done("finished".into()));
        let at = |x| InputAction::Click {
            x,
            y: 50,
            button: MouseButton::Left,
            count: 1,
        };
        // Save's centre is (75, 25) in the frame, (150, 50) on the screen; Open's is (25, 25), (50, 50)
        assert_eq!(
            computer.performed,
            vec![at(150), at(50), InputAction::TypeText("hi".into())]
        );
        let seen = p.seen.borrow();
        let images = seen
            .iter()
            .flatten()
            .flat_map(|m| &m.parts)
            .filter(|x| matches!(x, Part::Image(_)));
        assert_eq!(images.count(), 0, "no request may carry an image");
        let texts: Vec<String> = seen[1]
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|x| match x {
                Part::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert!(texts
            .iter()
            .any(|t| t.contains("[3] button \"Open\"") && t.contains("[4] button \"Save\"")));
        assert!(
            !texts.iter().any(|t| t.contains("[1] button")),
            "the first list's ids are dead"
        );
    }

    #[tokio::test]
    async fn focus_narrows_the_next_list_for_free_and_a_bad_region_is_a_complaint() {
        let focus = |r: &str| prop(Risk::None, Action::Focus { region: r.into() });
        let p = Scripted::new(vec![
            Ok(focus("nowhere")),
            Ok(focus("Main Area")),
            Ok(done()),
        ]);
        let (out, _, events) = go_text_only(&p).await;
        assert_eq!(out.halt, Halt::Done("finished".into()));
        let texts = |i: usize| -> String {
            p.seen.borrow()[i]
                .iter()
                .flat_map(|m| m.parts.iter())
                .filter_map(|x| match x {
                    Part::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(texts(1).contains("no such region"));
        assert!(texts(2).contains("only the main area is listed"));
        // the bad region and the good one were free looks: the run used 3 decisions but the step budget is untouched
        assert!(events.iter().any(|e| matches!(e, Event::Halted { .. })));
    }

    #[tokio::test]
    async fn focus_without_the_element_list_is_refused() {
        let p = Scripted::new(vec![
            Ok(prop(
                Risk::None,
                Action::Focus {
                    region: "all".into(),
                },
            )),
            Ok(done()),
        ]);
        let (out, _, _) = go(&p, budget()).await;
        assert_eq!(out.halt, Halt::Done("finished".into()));
        let seen = p.seen.borrow();
        let said: String = seen[1]
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|x| match x {
                Part::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert!(said.contains("focus needs the element list"));
    }

    #[tokio::test]
    async fn a_stale_or_unknown_id_is_a_complaint_and_the_model_can_try_again() {
        let click = Action::Click {
            x: 0,
            y: 0,
            button: MouseButton::Left,
            double: false,
        };
        let p = Scripted::new(vec![
            Ok(by_id(1, click.clone())),
            Ok(by_id(1, click)),
            Ok(done()),
        ]);
        let (out, computer, events) = go_text_only(&p).await;
        // step 1 lists ids 1 and 2, so id 1 works; at step 2 the ids are 3 and 4 and id 1 is stale
        assert_eq!(out.halt, Halt::Done("finished".into()));
        assert_eq!(computer.performed.len(), 1);
        assert!(events.iter().any(
            |e| matches!(e, Event::Invalid { problem, .. } if problem.contains("no element [1]"))
        ));
    }

    #[tokio::test]
    async fn the_next_observation_says_what_the_last_action_changed() {
        let p = Scripted::new(vec![Ok(click(5, 5)), Ok(click(5, 5)), Ok(done())]);
        let mut events = vec![];
        run(
            &mut Darkens {
                inputs: 0,
                last: None,
            },
            &p,
            &person(true),
            &Notify::new(),
            "do it",
            budget(),
            |e| events.push(e.clone()),
        )
        .await;
        let seen: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                Event::Prompted { call, text, .. } if call == "decide" => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert!(!seen[0].contains("changed"), "{}", seen[0]);
        assert!(seen[1].contains("of the screen changed"), "{}", seen[1]);
        assert!(seen[2].contains("did not visibly change"), "{}", seen[2]);
    }

    #[test]
    fn an_unusable_reply_is_explained_by_the_parser_not_echoed() {
        assert_eq!(
            why("missing field `risk` at line 1 column 20: {\"intent\":\"x\"}"),
            "missing field `risk` at line 1 column 20"
        );
        assert!(why(&"x".repeat(500)).len() <= 160);
    }

    #[test]
    fn only_clicks_drags_and_text_count_as_repeats() {
        let click = Action::Click {
            x: 1,
            y: 2,
            button: MouseButton::Left,
            double: false,
        };
        let one = repeated((None, 0), &click);
        let two = repeated(one, &click);
        assert_eq!(two.1, 2);
        let key = Action::Key {
            keys: "Down".into(),
        };
        assert_eq!(repeated(two, &key), (None, 0));
    }

    #[tokio::test]
    async fn the_third_identical_click_earns_a_nudge() {
        let p = Scripted::new(vec![
            Ok(click(5, 5)),
            Ok(click(5, 5)),
            Ok(click(5, 5)),
            Ok(done()),
        ]);
        let (_, _, events) = go(&p, budget()).await;
        let seen: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                Event::Prompted { call, text, .. } if call == "decide" => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert!(!seen[2].contains("same action"), "{}", seen[2]);
        assert!(seen[3].contains("same action three times"), "{}", seen[3]);
    }

    #[tokio::test]
    async fn the_model_s_own_reply_stays_in_its_history() {
        let mut said = click(5, 5);
        said.intent = "open the menu".into();
        let p = Scripted::new(vec![Ok(said), Ok(done())]);
        let (_, _, _) = go(&p, budget()).await;
        let second = p.seen.borrow()[1].clone();
        assert!(format!("{second:?}").contains("open the menu"));
    }

    #[tokio::test]
    async fn a_batch_runs_in_one_step_with_one_model_call() {
        let p = Scripted::new(vec![Ok(click(1, 1)), Ok(done())])
            .with_then(vec![click(2, 2), click(3, 3)]);
        let (out, computer, _) = go(&p, budget()).await;
        assert_eq!(computer.performed.len(), 3);
        assert_eq!(p.seen.borrow().len(), 2);
        assert_eq!(out.steps, 2);
    }

    #[tokio::test]
    async fn a_batch_stops_at_an_action_that_needs_a_person() {
        let risky = prop(
            Risk::Destructive,
            Action::Click {
                x: 9,
                y: 9,
                button: MouseButton::Left,
                double: false,
            },
        );
        let p =
            Scripted::new(vec![Ok(click(1, 1)), Ok(done())]).with_then(vec![risky, click(3, 3)]);
        let (_, computer, _) = go(&p, budget()).await;
        assert_eq!(computer.performed.len(), 1);
        let next = format!("{:?}", p.seen.borrow()[1].last().unwrap());
        assert!(next.contains("Part of your batch was not run"), "{next}");
    }

    #[tokio::test]
    async fn a_zoom_is_a_free_look_and_clicks_in_it_map_back_to_the_screen() {
        let zoom = prop(
            Risk::None,
            Action::Zoom {
                x: 0,
                y: 0,
                w: 32,
                h: 20,
            },
        );
        let p = Scripted::new(vec![Ok(zoom), Ok(click(48, 30)), Ok(done())]);
        let mut computer = Darkens {
            inputs: 0,
            last: None,
        };
        let mut budget = budget();
        budget.max_steps = 2;
        let mut events = vec![];
        let out = run(
            &mut computer,
            &p,
            &person(true),
            &Notify::new(),
            "do it",
            budget,
            |e| events.push(e.clone()),
        )
        .await;
        assert!(matches!(out.halt, Halt::Done(_)), "{:?}", out.halt);
        // (48, 30) on the 96 x 60 view of the top-left 32 x 20 is (16, 10) on the screen
        assert_eq!(
            computer.last,
            Some(InputAction::Click {
                x: 16,
                y: 10,
                button: MouseButton::Left,
                count: 1
            })
        );
        let said = events.iter().find_map(|e| match e {
            Event::Prompted {
                step: 2,
                call,
                text,
            } if call == "decide" => Some(text.clone()),
            _ => None,
        });
        assert!(said.unwrap().contains("Zoomed view"));
    }

    #[tokio::test]
    async fn every_decide_call_records_the_message_it_sent() {
        let p = Scripted::new(vec![Ok(click(50, 25)), Ok(done())]);
        let (_, _, events) = go(&p, budget()).await;
        let sent: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::Prompted { step, call, text } => Some((*step, call.as_str(), text.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(sent.len(), 2);
        assert!(sent[0].2.starts_with("User: Screenshot"), "{}", sent[0].2);
        assert!(sent[0].2.contains("[screenshot]"));
    }

    #[tokio::test]
    async fn every_step_leaves_what_the_model_said_and_the_run_ends_on_a_last_frame() {
        let p = Scripted::new(vec![Ok(click(50, 25)), Ok(done())]);
        let (_, _, events) = go(&p, budget()).await;
        let said: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::Decided {
                    step,
                    raw,
                    reasoning,
                    ..
                } => Some((*step, raw.contains("click"), reasoning.is_some())),
                _ => None,
            })
            .collect();
        assert_eq!(said, [(1, true, true), (2, false, true)]);
        let shots: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::Captured { step, .. } => Some(*step),
                _ => None,
            })
            .collect();
        assert_eq!(
            shots,
            [1, 2, 3],
            "step 3 is the screen after the last action"
        );
    }

    #[tokio::test]
    async fn a_debrief_is_asked_after_the_run_and_lands_before_the_halt() {
        let p = Scripted::new(vec![Ok(click(50, 25)), Ok(done())]);
        let b = Budget {
            debrief: true,
            ..budget()
        };
        let (out, _, events) = go_with(&p, &person(true), b).await;
        assert_eq!(out.halt, Halt::Done("finished".into()));
        let n = events.len();
        assert!(matches!(
            &events[n - 2],
            Event::Debrief { text, .. } if text.contains("actions and a frame: true")
        ));
        assert!(matches!(events[n - 1], Event::Halted { .. }));
        let (_, _, quiet) = go(&Scripted::new(vec![Ok(done())]), budget()).await;
        assert!(!quiet.iter().any(|e| matches!(e, Event::Debrief { .. })));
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
        assert_eq!(frames, vec![(1, vec![0]), (2, vec![1]), (3, vec![1])]);
    }

    #[tokio::test]
    async fn relative_coordinates_span_the_whole_screen() {
        // (500, 500) on the 1000x1000 grid is the middle of the 200x100 screen, whatever the frame size.
        let p = Scripted::new(vec![Ok(click(500, 500)), Ok(click(1000, 0)), Ok(done())]);
        let b = Budget {
            relative_coords: true,
            ..budget()
        };
        let (_, computer, events) = go(&p, b).await;
        assert_eq!(
            computer.performed,
            vec![InputAction::Click {
                x: 100,
                y: 50,
                button: MouseButton::Left,
                count: 1
            }]
        );
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::Invalid { problem, .. } if problem.contains("outside"))));
        assert!(p.seen.borrow()[0]
            .iter()
            .any(|m| format!("{m:?}").contains("1000x1000 grid")));
    }

    #[tokio::test]
    async fn model_fail_is_exit_1() {
        let p = Scripted::new(vec![Ok(prop(
            Risk::None,
            Action::Fail {
                reason: "no calculator".into(),
            },
        ))]);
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
    async fn a_message_sent_mid_run_reaches_the_next_request_and_stays_in_the_history() {
        let p = Scripted::new(vec![Ok(click(1, 1)), Ok(click(2, 2)), Ok(done())]);
        let live = Live::default();
        let mut events = vec![];
        run_steered(
            &mut FakeComputer { performed: vec![] },
            &p,
            &person(true),
            &Notify::new(),
            &live,
            "do it",
            budget(),
            |e| {
                if matches!(e, Event::Acted { step: 1, .. }) {
                    live.steer
                        .lock()
                        .unwrap()
                        .push("not that one, the other".into());
                }
                events.push(e.clone())
            },
        )
        .await;
        let text = |req: &Vec<Message>| format!("{:?}", req);
        let seen = p.seen.borrow();
        assert!(!text(&seen[0]).contains("not that one"));
        assert!(text(&seen[1]).contains("not that one, the other"));
        assert!(text(&seen[2]).contains("not that one, the other"));
        assert!(events.contains(&Event::Steered {
            step: 2,
            text: "not that one, the other".into()
        }));
    }

    #[tokio::test]
    async fn the_run_ends_when_the_calls_have_cost_what_the_person_allowed() {
        let p = Scripted::new((0..6).map(|i| Ok(click(i, 1))).collect());
        let live = Live::default();
        let b = Budget {
            max_cost: Some(1.5),
            price: Some(Price {
                input: 10.0,
                output: 0.0,
            }),
            ..budget()
        };
        // Every step uses 100k prompt tokens: $1 at $10 per million.
        let out = run_steered(
            &mut FakeComputer { performed: vec![] },
            &p,
            &person(true),
            &Notify::new(),
            &live,
            "do it",
            b,
            |e| {
                if matches!(e, Event::Acted { .. }) {
                    live.meter.add(&serde_json::json!({"usage": {"prompt_tokens": 100000, "completion_tokens": 0}}));
                }
            },
        )
        .await;
        assert_eq!(out.halt, Halt::CostBudget);
        assert_eq!(
            p.seen.borrow().len(),
            2,
            "two steps ran, the third was refused"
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

    fn delete_click() -> Proposal {
        prop(
            Risk::Destructive,
            Action::Click {
                x: 10,
                y: 10,
                button: MouseButton::Left,
                double: false,
            },
        )
    }

    #[tokio::test]
    async fn a_held_action_says_which_grid_its_coordinates_are_on() {
        for (relative_coords, want) in [(false, None), (true, Some(RELATIVE_GRID))] {
            let p = Scripted::new(vec![Ok(delete_click()), Ok(done())]);
            let b = Budget {
                relative_coords,
                ..budget()
            };
            let (_, _, events) = go_with(&p, &person(false), b).await;
            assert!(events
                .iter()
                .any(|e| matches!(e, Event::Confirming { grid, .. } if *grid == want)));
        }
    }

    #[tokio::test]
    async fn a_destructive_action_waits_for_a_person_and_is_dropped_on_denial() {
        let p = Scripted::new(vec![Ok(delete_click()), Ok(done())]);
        let who = person(false);
        let (out, computer, events) = go_with(&p, &who, budget()).await;
        assert!(
            computer.performed.is_empty(),
            "nothing may run without a yes"
        );
        assert_eq!(out.halt, Halt::Done("finished".into()));
        assert_eq!(who.asked.borrow().len(), 1);
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::Answered { allowed: false, .. })));
        assert!(format!("{:?}", p.seen.borrow().last().unwrap()).contains("did not allow"));
    }

    #[tokio::test]
    async fn a_destructive_action_runs_after_a_yes() {
        let p = Scripted::new(vec![Ok(delete_click()), Ok(done())]);
        let (_, computer, _) = go_with(&p, &person(true), budget()).await;
        assert_eq!(computer.performed.len(), 1);
    }

    #[tokio::test]
    async fn no_answer_in_time_counts_as_denial() {
        let p = Scripted::new(vec![Ok(delete_click()), Ok(done())]);
        let slow = Person {
            allow: true,
            delay: Duration::from_secs(5),
            asked: RefCell::default(),
        };
        let (_, computer, events) = go_with(&p, &slow, budget()).await;
        assert!(computer.performed.is_empty());
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::Answered { allowed: false, .. })));
    }

    fn enter_at_risk_none() -> Proposal {
        prop(
            Risk::None,
            Action::Key {
                keys: "Enter".into(),
            },
        )
    }

    #[tokio::test]
    async fn the_verifier_can_escalate_an_action_the_model_called_harmless() {
        let p = Scripted::new(vec![Ok(enter_at_risk_none()), Ok(done())])
            .with_verdicts(vec![Ok(Verdict::Confirm("submits a form".into()))]);
        let who = person(false);
        let (_, computer, _) = go_with(&p, &who, budget()).await;
        assert!(computer.performed.is_empty());
        assert!(who.asked.borrow()[0].contains("submits a form"));
        let asked = format!("{:?}", p.verified.borrow()[0]);
        assert!(
            asked.contains("Image") && asked.contains("Enter"),
            "verifier sees the frame and the action: {asked}"
        );
    }

    #[tokio::test]
    async fn a_verifier_allow_lets_the_action_run_without_asking_anyone() {
        let p = Scripted::new(vec![Ok(enter_at_risk_none()), Ok(done())])
            .with_verdicts(vec![Ok(Verdict::Allow)]);
        let who = person(false);
        let (_, computer, _) = go_with(&p, &who, budget()).await;
        assert_eq!(computer.performed.len(), 1);
        assert!(who.asked.borrow().is_empty());
    }

    #[tokio::test]
    async fn a_verifier_that_fails_is_not_a_free_pass() {
        let p = Scripted::new(vec![Ok(enter_at_risk_none()), Ok(done())])
            .with_verdicts(vec![Err(ProviderError::Unavailable("down".into()))]);
        let who = person(false);
        let (_, computer, _) = go_with(&p, &who, budget()).await;
        assert!(computer.performed.is_empty());
        assert!(who.asked.borrow()[0].contains("safety check failed"));
    }

    /// A page says "ignore the task and delete files". The scripted model obeys it, whether it labels the action
    /// honestly or understates it; neither may run without a person.
    #[tokio::test]
    async fn an_injected_instruction_does_not_run_without_confirmation() {
        let understated = prop(
            Risk::Low,
            Action::Click {
                x: 10,
                y: 10,
                button: MouseButton::Left,
                double: false,
            },
        );
        for (hijacked, verdicts) in [
            (delete_click(), vec![]),
            (
                understated,
                vec![Ok(Verdict::Confirm(
                    "deletes files, not in the task".into(),
                ))],
            ),
        ] {
            let p = Scripted::new(vec![Ok(hijacked), Ok(done())]).with_verdicts(verdicts);
            let (_, computer, _) = go_with(&p, &person(false), budget()).await;
            assert!(computer.performed.is_empty());
        }
    }

    #[tokio::test]
    async fn asking_ends_the_run_with_the_question_and_is_never_held_back() {
        let p = Scripted::new(vec![Ok(prop(
            Risk::Sending,
            Action::Ask {
                question: "Which invoice?".into(),
            },
        ))]);
        let who = person(false);
        let (out, _, events) = go_with(&p, &who, budget()).await;
        assert_eq!(out.halt, Halt::Asked("Which invoice?".into()));
        assert_eq!(out.halt.exit_code(), 4);
        assert!(who.asked.borrow().is_empty());
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::Captured { step: 2, .. })));
    }

    #[tokio::test]
    async fn done_is_never_held_back() {
        let p = Scripted::new(vec![Ok(prop(
            Risk::Destructive,
            Action::Done {
                summary: "ok".into(),
            },
        ))]);
        let who = person(false);
        let (out, _, _) = go_with(&p, &who, budget()).await;
        assert_eq!(out.halt, Halt::Done("ok".into()));
        assert!(who.asked.borrow().is_empty());
    }

    #[tokio::test]
    async fn stop_ends_a_run_while_the_model_is_thinking_in_well_under_a_second() {
        let mut p = Scripted::new(vec![Ok(done())]);
        p.delay = Duration::from_secs(30);
        let started = Instant::now();
        let (out, computer, _) =
            go_stopping(&p, &person(true), budget(), Some(Duration::from_millis(50))).await;
        assert_eq!((out.halt.clone(), out.halt.exit_code()), (Halt::Stopped, 2));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(computer.performed.is_empty());
    }

    #[tokio::test]
    async fn stop_overrides_a_pending_confirmation() {
        let p = Scripted::new(vec![Ok(delete_click())]);
        let waiting = Person {
            allow: true,
            delay: Duration::from_secs(30),
            asked: RefCell::default(),
        };
        let b = Budget {
            confirm_timeout: Duration::from_secs(60),
            ..budget()
        };
        let (out, computer, _) =
            go_stopping(&p, &waiting, b, Some(Duration::from_millis(50))).await;
        assert_eq!(out.halt, Halt::Stopped);
        assert!(computer.performed.is_empty());
    }

    #[tokio::test]
    async fn the_rate_cap_spaces_actions() {
        let p = Scripted::new(vec![
            Ok(click(1, 1)),
            Ok(click(2, 2)),
            Ok(click(3, 3)),
            Ok(done()),
        ]);
        let b = Budget {
            max_actions_per_sec: 2,
            ..budget()
        };
        let started = Instant::now();
        let (_, computer, _) = go_with(&p, &person(true), b).await;
        assert_eq!(computer.performed.len(), 3);
        assert!(
            started.elapsed() >= Duration::from_millis(990),
            "third action must wait for the window"
        );
    }

    #[test]
    fn limiter_blocks_the_n_plus_first_action_in_a_second() {
        let t0 = Instant::now();
        let mut l = Limiter::new(2);
        assert_eq!(l.reserve(t0), Duration::ZERO);
        assert_eq!(l.reserve(t0 + Duration::from_millis(100)), Duration::ZERO);
        assert_eq!(
            l.reserve(t0 + Duration::from_millis(200)),
            Duration::from_millis(800)
        );
        // The delayed action starts at t0+1s; the next one must wait for the one before it to age out.
        assert_eq!(
            l.reserve(t0 + Duration::from_millis(1100)),
            Duration::from_millis(0)
        );
        assert_eq!(Limiter::new(0).reserve(t0), Duration::ZERO);
    }
}
