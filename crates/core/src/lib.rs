// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Core types for the computer-use agent. See docs/adr/0004.

pub mod action;
pub mod agent;
pub mod backends;
pub mod computer;
pub mod diff;
pub mod geometry;
pub mod keys;
pub mod perceive;
pub mod policy;
pub mod provider;
pub mod zoom;

pub use action::{Action, ActionError, Proposal, Risk, Step};
pub use agent::{run, run_steered, Budget, Confirmer, Event, Halt, Live, Outcome};
pub use computer::{Computer, ComputerError, Frame, InputAction, MouseButton};
pub use perceive::{Element, Perceiver};
pub use provider::{
    system_prompt, Decided, Message, OpenAiConfig, OpenAiProvider, Part, Price, Provider,
    ProviderError, Role, Usage, UsageMeter, Verdict, SYSTEM_PROMPT,
};
