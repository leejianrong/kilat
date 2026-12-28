// Copyright 2026 Freefall contributors
// SPDX-License-Identifier: Apache-2.0

/// Maps points from the pixel space of a frame the model saw to real screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    pub frame_w: u32,
    pub frame_h: u32,
    pub screen_w: u32,
    pub screen_h: u32,
}

impl Scale {
    /// Returns `None` if the point lies outside the frame or any dimension is zero.
    pub fn to_screen(&self, x: u32, y: u32) -> Option<(u32, u32)> {
        if self.frame_w == 0 || self.frame_h == 0 || x >= self.frame_w || y >= self.frame_h {
            return None;
        }
        let sx = (u64::from(x) * u64::from(self.screen_w) / u64::from(self.frame_w)) as u32;
        let sy = (u64::from(y) * u64::from(self.screen_h) / u64::from(self.frame_h)) as u32;
        Some((sx, sy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Scale {
        Scale {
            frame_w: 1000,
            frame_h: 500,
            screen_w: 2000,
            screen_h: 1000,
        }
    }

    #[test]
    fn scales_up() {
        assert_eq!(s().to_screen(500, 250), Some((1000, 500)));
    }

    #[test]
    fn rejects_out_of_frame() {
        assert_eq!(s().to_screen(1000, 0), None);
        assert_eq!(s().to_screen(0, 500), None);
    }

    #[test]
    fn rejects_zero_frame() {
        let z = Scale { frame_w: 0, ..s() };
        assert_eq!(z.to_screen(0, 0), None);
    }
}
