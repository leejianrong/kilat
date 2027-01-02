// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Controls that have no text: OmniParser's `icon_detect_v3` (MIT, YOLOv9-E) at 800 px on the CPU. The export has three
//! stride heads, each a class map and a left/top/right/bottom distance map (see bench/engines/omniparser_v3.py).

use std::path::Path;
use std::sync::Mutex;

use image::imageops::{resize, FilterType};
use image::{Rgb, RgbImage};
use ort::session::Session;
use ort::value::Tensor;

use crate::{ensure_detector, open, OcrError};

const SIZE: u32 = 800;
const STRIDES: [f32; 3] = [8.0, 16.0, 32.0];
const CONF: f32 = 0.05;
const IOU: f32 = 0.45;
const MAX_CANDIDATES: usize = 3000;

#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    pub score: f32,
    /// x, y, width, height in image pixels.
    pub bounds: [u32; 4],
}

pub struct Detector(Mutex<Session>);

impl Detector {
    pub fn load(threads: usize) -> Result<Self, OcrError> {
        Self::from_file(&ensure_detector()?, threads)
    }

    pub fn from_file(path: &Path, threads: usize) -> Result<Self, OcrError> {
        Ok(Self(Mutex::new(open(path, threads, true)?)))
    }

    pub fn detect(&self, img: &RgbImage) -> Result<Vec<Detection>, OcrError> {
        let (input, scale) = letterbox(img);
        let mut s = self.0.lock().unwrap();
        let name = s.inputs()[0].name().to_string();
        let shape = [1usize, 3, SIZE as usize, SIZE as usize];
        let res = s.run(ort::inputs![name => Tensor::from_array((shape, input))?])?;
        let mut maps = Vec::new();
        for i in 0..6 {
            let (sh, data) = res[i].try_extract_tensor::<f32>()?;
            maps.push((sh[sh.len() - 1] as usize, data));
        }
        Ok(decode(&maps, scale, img.width(), img.height()))
    }
}

/// Fit inside the square, anchored top-left, grey padding, 0..1 floats, NCHW.
fn letterbox(img: &RgbImage) -> (Vec<f32>, f32) {
    let scale = (SIZE as f32 / img.width() as f32).min(SIZE as f32 / img.height() as f32);
    let (w, h) = (
        (img.width() as f32 * scale).round() as u32,
        (img.height() as f32 * scale).round() as u32,
    );
    let small = resize(img, w.max(1), h.max(1), FilterType::Triangle);
    let plane = (SIZE * SIZE) as usize;
    let mut data = vec![114.0 / 255.0; 3 * plane];
    for (x, y, px) in small.enumerate_pixels() {
        for c in 0..3 {
            data[c * plane + (y * SIZE + x) as usize] = px[c] as f32 / 255.0;
        }
    }
    (data, scale)
}

/// `maps` is cls0, ltrb0, cls1, ltrb1, cls2, ltrb2 as (grid side, data): cls is g*g, ltrb is 4*g*g.
fn decode(maps: &[(usize, &[f32])], scale: f32, iw: u32, ih: u32) -> Vec<Detection> {
    let mut cand: Vec<(f32, [f32; 4])> = Vec::new();
    for (k, stride) in STRIDES.iter().enumerate() {
        let (g, cls) = maps[2 * k];
        let (_, ltrb) = maps[2 * k + 1];
        let n = g * g;
        for i in 0..n {
            let score = 1.0 / (1.0 + (-cls[i]).exp());
            if score <= CONF {
                continue;
            }
            let (cx, cy) = ((i % g) as f32 + 0.5, (i / g) as f32 + 0.5);
            cand.push((
                score,
                [
                    (cx - ltrb[i]) * stride,
                    (cy - ltrb[n + i]) * stride,
                    (cx + ltrb[2 * n + i]) * stride,
                    (cy + ltrb[3 * n + i]) * stride,
                ],
            ));
        }
    }
    cand.sort_by(|a, b| b.0.total_cmp(&a.0));
    cand.truncate(MAX_CANDIDATES);
    let mut kept: Vec<(f32, [f32; 4])> = Vec::new();
    for c in cand {
        if kept.iter().all(|k| iou(&k.1, &c.1) <= IOU) {
            kept.push(c);
        }
    }
    kept.into_iter()
        .filter_map(|(score, b)| {
            let x0 = (b[0] / scale).clamp(0.0, iw as f32);
            let y0 = (b[1] / scale).clamp(0.0, ih as f32);
            let x1 = (b[2] / scale).clamp(0.0, iw as f32);
            let y1 = (b[3] / scale).clamp(0.0, ih as f32);
            let (x0, y0, x1, y1) = (
                x0.round() as u32,
                y0.round() as u32,
                x1.round() as u32,
                y1.round() as u32,
            );
            (x1 > x0 && y1 > y0).then_some(Detection {
                score,
                bounds: [x0, y0, x1 - x0, y1 - y0],
            })
        })
        .collect()
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let iw = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let ih = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let inter = iw * ih;
    let area = |r: &[f32; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    inter / (area(a) + area(b) - inter)
}

/// Digits as 3x5 bitmaps, one row per 3 bits, for labelling marked screenshots without a font file.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// A copy of the image with each box outlined in red and, when it has an id, the id in a red tag at its top-left corner.
pub fn annotate(img: &RgbImage, boxes: &[([u32; 4], Option<u32>)]) -> RgbImage {
    let mut out = img.clone();
    let red = Rgb([255, 0, 0]);
    let mut put = |x: u32, y: u32, c: Rgb<u8>| {
        if x < out.width() && y < out.height() {
            out.put_pixel(x, y, c);
        }
    };
    for &([x, y, w, h], id) in boxes {
        for i in 0..w {
            put(x + i, y, red);
            put(x + i, y + h.saturating_sub(1), red);
        }
        for j in 0..h {
            put(x, y + j, red);
            put(x + w.saturating_sub(1), y + j, red);
        }
        if let Some(id) = id {
            let digits: Vec<usize> = id
                .to_string()
                .bytes()
                .map(|b| (b - b'0') as usize)
                .collect();
            let (scale, tag_w) = (2u32, digits.len() as u32 * 8 + 2);
            for ty in 0..(5 * scale + 2) {
                for tx in 0..tag_w {
                    put(x + tx, y + ty, red);
                }
            }
            for (k, d) in digits.iter().enumerate() {
                for (row, bits) in DIGITS[*d].iter().enumerate() {
                    for col in 0..3u32 {
                        if bits >> (2 - col) & 1 == 1 {
                            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                                put(
                                    x + 1 + k as u32 * 8 + col * scale + dx,
                                    y + 1 + row as u32 * scale + dy,
                                    Rgb([255, 255, 255]),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_boxes_keep_only_the_best_score() {
        // One stride-8 head with a 2x2 grid: cells 0 and 1 both predict a box over the same region.
        let cls = [3.0f32, 1.0, -9.0, -9.0];
        let mut ltrb = [0.0f32; 16];
        // cell 0 centre (0.5, 0.5): l=.5 t=.5 r=1.5 b=1.5 -> x 0..16, y 0..16
        // cell 1 centre (1.5, 0.5): l=1.5 t=.5 r=.5 b=1.5 -> the same box
        ltrb[0] = 0.5;
        ltrb[1] = 1.5; // l
        ltrb[4] = 0.5;
        ltrb[5] = 0.5; // t
        ltrb[8] = 1.5;
        ltrb[9] = 0.5; // r
        ltrb[12] = 1.5;
        ltrb[13] = 1.5; // b
        let empty: [f32; 1] = [-9.0];
        let e4 = [0.0f32; 4];
        let maps: Vec<(usize, &[f32])> = vec![
            (2, &cls),
            (2, &ltrb),
            (1, &empty),
            (1, &e4),
            (1, &empty),
            (1, &e4),
        ];
        let d = decode(&maps, 0.5, 100, 100);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].bounds, [0, 0, 32, 32]);
    }

    #[test]
    fn letterbox_anchors_top_left_and_pads_grey() {
        let img = RgbImage::from_pixel(400, 200, Rgb([255, 255, 255]));
        let (data, scale) = letterbox(&img);
        assert_eq!(scale, 2.0);
        let plane = (SIZE * SIZE) as usize;
        assert_eq!(data[0], 1.0);
        assert!((data[plane - 1] - 114.0 / 255.0).abs() < 1e-6);
    }
}
