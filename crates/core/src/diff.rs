// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! How much of the screen changed between two screenshots, so the model can be told what its last action did.

use image::{imageops::FilterType, DynamicImage};

/// The comparison grid: small enough to be fast, fine enough to see a dialog open or a cell change.
const W: u32 = 160;
const H: u32 = 100;
/// A grid cell counts as changed when its brightness moves by more than this (of 255).
const CELL_DELTA: i16 = 24;
/// Below this share of changed cells the screen counts as unchanged: a clock tick or a blinking cursor.
const NOISE: f32 = 0.003;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Change {
    /// Share of the screen that changed, 0 to 1.
    pub share: f32,
    /// Bounding box of the changed cells as fractions of the frame: left, top, right, bottom.
    pub bbox: [f32; 4],
}

fn grid(jpeg: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?;
    Some(
        DynamicImage::ImageLuma8(img.to_luma8())
            .resize_exact(W, H, FilterType::Triangle)
            .to_luma8()
            .into_raw(),
    )
}

/// `None` when either frame cannot be read; `Some(None)` when nothing visible changed.
pub fn compare(before: &[u8], after: &[u8]) -> Option<Option<Change>> {
    let (a, b) = (grid(before)?, grid(after)?);
    let (mut n, mut x0, mut y0, mut x1, mut y1) = (0u32, W, H, 0, 0);
    for (i, (p, q)) in a.iter().zip(&b).enumerate() {
        if (*p as i16 - *q as i16).abs() > CELL_DELTA {
            let (x, y) = (i as u32 % W, i as u32 / W);
            n += 1;
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    let share = n as f32 / (W * H) as f32;
    if share < NOISE {
        return Some(None);
    }
    let f = |v: u32, of: u32| v as f32 / of as f32;
    Some(Some(Change {
        share,
        bbox: [f(x0, W), f(y0, H), f(x1 + 1, W), f(y1 + 1, H)],
    }))
}

/// The line the model reads after an action. `w` and `h` are the frame size, so the box is in its pixels.
pub fn describe(change: Option<Change>, w: u32, h: u32) -> String {
    match change {
        None => "The screen did not visibly change after your last action.".into(),
        Some(c) => {
            let px = |f: f32, of: u32| (f * of as f32).round() as u32;
            format!(
                "About {}% of the screen changed after your last action, within ({}, {}) to ({}, {}).",
                (c.share * 100.0).round().max(1.0),
                px(c.bbox[0], w),
                px(c.bbox[1], h),
                px(c.bbox[2], w),
                px(c.bbox[3], h)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{codecs::jpeg::JpegEncoder, ExtendedColorType};

    fn shot(paint: impl Fn(u32, u32) -> u8) -> Vec<u8> {
        let (w, h) = (320u32, 200u32);
        let raw: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| paint(x, y))
            .collect();
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 90)
            .encode(&raw, w, h, ExtendedColorType::L8)
            .unwrap();
        out
    }

    #[test]
    fn identical_frames_did_not_change() {
        let a = shot(|_, _| 200);
        assert_eq!(compare(&a, &a), Some(None));
    }

    #[test]
    fn a_dialog_is_a_change_with_a_box_around_it() {
        let before = shot(|_, _| 220);
        let after = shot(|x, y| {
            if (100..220).contains(&x) && (60..140).contains(&y) {
                20
            } else {
                220
            }
        });
        let c = compare(&before, &after).unwrap().expect("changed");
        assert!(c.share > 0.1 && c.share < 0.2, "{}", c.share);
        assert!(c.bbox[0] > 0.25 && c.bbox[2] < 0.75, "{:?}", c.bbox);
        assert!(describe(Some(c), 1280, 800).contains("% of the screen changed"));
    }

    #[test]
    fn a_tiny_flicker_is_noise() {
        let before = shot(|_, _| 220);
        let after = shot(|x, y| if x < 6 && y < 4 { 0 } else { 220 });
        assert_eq!(compare(&before, &after), Some(None));
    }

    #[test]
    fn unreadable_frames_say_nothing() {
        assert_eq!(compare(&[1], &[2]), None);
    }
}
