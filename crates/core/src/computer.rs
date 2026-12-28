// Copyright 2026 Freefall contributors
// SPDX-License-Identifier: Apache-2.0

/// One captured screen image, JPEG encoded, with the logical screen size it came from.
#[derive(Debug, Clone)]
pub struct Frame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub screen_width: u32,
    pub screen_height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
}

/// Input in real screen coordinates. Frame-to-screen mapping happens before this point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputAction {
    MoveTo { x: u32, y: u32 },
    Click { x: u32, y: u32, button: MouseButton },
    TypeText(String),
}

#[derive(Debug, thiserror::Error)]
pub enum ComputerError {
    #[error("unsupported on this system: {0}")]
    Unsupported(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("backend failure: {0}")]
    Backend(String),
}

/// The machine being driven. One implementation per OS and display server, plus fakes for tests.
#[allow(async_fn_in_trait)]
pub trait Computer {
    async fn capture(&mut self) -> Result<Frame, ComputerError>;
    async fn perform(&mut self, action: &InputAction) -> Result<(), ComputerError>;
}
