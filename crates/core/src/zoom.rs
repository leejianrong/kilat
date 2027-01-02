// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The `zoom` action: one observation that shows a box of the screen enlarged. Coordinates the model gives while looking at it
//! are pixels of the enlarged image; [`View::to_frame`] maps them back to the whole frame before anything else checks them.

use image::{imageops::FilterType, ImageFormat};

use crate::action::{Action, ActionError};

/// The longest side of an enlarged view, and the most it is magnified.
const MAX_SIDE: u32 = 1280;
const MAX_FACTOR: f32 = 3.0;

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// The box in whole-frame pixels.
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// Size of the enlarged image the model is shown.
    pub out_w: u32,
    pub out_h: u32,
}

impl View {
    fn point(&self, x: u32, y: u32) -> Result<(u32, u32), ActionError> {
        if x >= self.out_w || y >= self.out_h {
            return Err(ActionError::OutOfBounds(
                x,
                y,
                self.out_w - 1,
                self.out_h - 1,
            ));
        }
        Ok((
            self.x + x * self.w / self.out_w,
            self.y + y * self.h / self.out_h,
        ))
    }

    /// The same action with its coordinates in whole-frame pixels.
    pub fn to_frame(&self, action: &Action) -> Result<Action, ActionError> {
        Ok(match action {
            Action::Click {
                x,
                y,
                button,
                double,
            } => {
                let (x, y) = self.point(*x, *y)?;
                Action::Click {
                    x,
                    y,
                    button: *button,
                    double: *double,
                }
            }
            Action::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
            } => {
                let (from_x, from_y) = self.point(*from_x, *from_y)?;
                let (to_x, to_y) = self.point(*to_x, *to_y)?;
                Action::Drag {
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                }
            }
            Action::Scroll { x, y, steps } => {
                let (x, y) = self.point(*x, *y)?;
                Action::Scroll {
                    x,
                    y,
                    steps: *steps,
                }
            }
            other => other.clone(),
        })
    }

    pub fn describe(&self) -> String {
        format!(
            "Zoomed view of the area ({}, {}) to ({}, {}), enlarged to {}x{}. Coordinates you give now are pixels of this enlarged image.",
            self.x,
            self.y,
            self.x + self.w,
            self.y + self.h,
            self.out_w,
            self.out_h
        )
    }
}

/// Crops `jpeg` to the box and enlarges it. `None` if the frame cannot be read or the box is empty.
pub fn crop(jpeg: &[u8], x: u32, y: u32, w: u32, h: u32) -> Option<(Vec<u8>, View)> {
    let img = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).ok()?;
    let (x, y) = (
        x.min(img.width().saturating_sub(1)),
        y.min(img.height().saturating_sub(1)),
    );
    let (w, h) = (w.min(img.width() - x), h.min(img.height() - y));
    if w == 0 || h == 0 {
        return None;
    }
    let factor = (MAX_SIDE as f32 / w.max(h) as f32).clamp(1.0, MAX_FACTOR);
    let (out_w, out_h) = ((w as f32 * factor) as u32, (h as f32 * factor) as u32);
    let view = img
        .crop_imm(x, y, w, h)
        .resize_exact(out_w, out_h, FilterType::Lanczos3)
        .to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(&view)
        .ok()?;
    Some((
        out,
        View {
            x,
            y,
            w,
            h,
            out_w,
            out_h,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computer::MouseButton;

    fn frame() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(640, 400, image::Rgb([200, 200, 200]));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut out)
            .encode_image(&img)
            .unwrap();
        out
    }

    #[test]
    fn the_box_is_enlarged_up_to_three_times() {
        let (jpeg, v) = crop(&frame(), 100, 50, 200, 100).unwrap();
        assert_eq!((v.out_w, v.out_h), (600, 300));
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (600, 300));
    }

    #[test]
    fn a_click_in_the_view_lands_on_the_same_spot_of_the_frame() {
        let (_, v) = crop(&frame(), 100, 50, 200, 100).unwrap();
        let click = Action::Click {
            x: 300,
            y: 150,
            button: MouseButton::Left,
            double: false,
        };
        assert_eq!(
            v.to_frame(&click).unwrap(),
            Action::Click {
                x: 200,
                y: 100,
                button: MouseButton::Left,
                double: false
            }
        );
    }

    #[test]
    fn a_point_outside_the_view_is_rejected_with_the_view_size() {
        let (_, v) = crop(&frame(), 100, 50, 200, 100).unwrap();
        let click = Action::Click {
            x: 600,
            y: 0,
            button: MouseButton::Left,
            double: false,
        };
        assert_eq!(
            v.to_frame(&click),
            Err(ActionError::OutOfBounds(600, 0, 599, 299))
        );
    }
}
