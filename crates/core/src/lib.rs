// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Core types for the computer-use agent. See docs/adr/0004.

pub mod action;
pub mod agent;
pub mod backends;
pub mod computer;
pub mod geometry;
pub mod keys;
pub mod provider;

pub use action::{Action, ActionError, Step};
pub use agent::{run, Budget, Event, Halt, Outcome};
pub use computer::{Computer, ComputerError, Frame, InputAction, MouseButton};
pub use provider::{Message, OpenAiConfig, OpenAiProvider, Part, Provider, ProviderError, Role};
