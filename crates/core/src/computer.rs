// Copyright 2026 Kilat contributors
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
}

/// Input in real screen coordinates. Frame-to-screen mapping happens before this point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputAction {
    Click {
        x: u32,
        y: u32,
        button: MouseButton,
        count: u8,
    },
    Drag {
        from: (u32, u32),
        to: (u32, u32),
    },
    /// Positive `steps` scroll down.
    Scroll {
        x: u32,
        y: u32,
        steps: i32,
    },
    TypeText(String),
    /// Keysyms pressed in order and released in reverse: modifiers first, the key last.
    Keys(Vec<i32>),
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
