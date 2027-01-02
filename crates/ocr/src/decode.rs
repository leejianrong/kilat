// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Pre- and post-processing around the two networks: no OpenCV, axis-aligned boxes (UI text is upright).

use image::imageops::{resize, FilterType};
use image::RgbImage;
use ort::session::Session;

use crate::OcrError;

pub const REC_BATCH: usize = 8;
pub const MIN_TEXT_SCORE: f32 = 0.5;
const REC_H: u32 = 48;
/// RapidOCR pads a batch to its widest crop instead of squashing long lines into 320 px; this only stops a runaway box.
const REC_MAX_W: u32 = 2048;
const DET_MIN_SIDE: u32 = 736;
const DET_MAX_SIDE: u32 = 2000;
const THRESH: f32 = 0.3;
const BOX_SCORE: f32 = 0.5;
const UNCLIP: f32 = 1.6;
const MIN_BOX: u32 = 3;

fn norm(v: u8) -> f32 {
    (v as f32 / 255.0 - 0.5) / 0.5
}

/// NCHW data, the network's (w, h) and the factors back to image pixels.
pub fn det_input(img: &RgbImage) -> (Vec<f32>, (usize, usize), (f32, f32)) {
    let (w0, h0) = (img.width() as f32, img.height() as f32);
    let mut ratio = 1.0f32;
    if w0.min(h0) < DET_MIN_SIDE as f32 {
        ratio = DET_MIN_SIDE as f32 / w0.min(h0);
    }
    if w0.max(h0) * ratio > DET_MAX_SIDE as f32 {
        ratio = DET_MAX_SIDE as f32 / w0.max(h0);
    }
    let round32 = |v: f32| ((v * ratio / 32.0).round() as u32).max(1) * 32;
    let (w, h) = (round32(w0), round32(h0));
    let small = resize(img, w, h, FilterType::Triangle);
    let plane = (w * h) as usize;
    let mut data = vec![0f32; 3 * plane];
    for (i, px) in small.pixels().enumerate() {
        for c in 0..3 {
            data[c * plane + i] = norm(px[c]);
        }
    }
    (
        data,
        (w as usize, h as usize),
        (w0 / w as f32, h0 / h as f32),
    )
}

/// Boxes from the probability map: threshold, connected components, score filter, unclip, scale to the image.
pub fn boxes(
    prob: &[f32],
    w: usize,
    h: usize,
    sx: f32,
    sy: f32,
    iw: u32,
    ih: u32,
) -> Vec<[u32; 4]> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if seen[start] || prob[start] <= THRESH {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        let (mut sum, mut n) = (0f32, 0u32);
        seen[start] = true;
        stack.push(start);
        while let Some(p) = stack.pop() {
            let (x, y) = (p % w, p / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            sum += prob[p];
            n += 1;
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let q = ny as usize * w + nx as usize;
                if !seen[q] && prob[q] > THRESH {
                    seen[q] = true;
                    stack.push(q);
                }
            }
        }
        let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        if sum / (n as f32) < BOX_SCORE || bw.min(bh) < MIN_BOX as f32 {
            continue;
        }
        let d = bw * bh * UNCLIP / (2.0 * (bw + bh));
        let fx0 = ((x0 as f32 - d) * sx).max(0.0);
        let fy0 = ((y0 as f32 - d) * sy).max(0.0);
        let fx1 = ((x1 as f32 + 1.0 + d) * sx).min(iw as f32);
        let fy1 = ((y1 as f32 + 1.0 + d) * sy).min(ih as f32);
        let (bw, bh) = ((fx1 - fx0) as u32, (fy1 - fy0) as u32);
        if bw >= MIN_BOX && bh >= MIN_BOX {
            out.push([fx0 as u32, fy0 as u32, bw, bh]);
        }
    }
    out
}

/// Crops resized to height 48, padded to the widest in the batch: (shape, NCHW data).
pub fn rec_batch(img: &RgbImage, crops: &[[u32; 4]]) -> ([usize; 4], Vec<f32>) {
    let widths: Vec<u32> = crops
        .iter()
        .map(|b| ((REC_H as f32 * b[2] as f32 / b[3] as f32).ceil() as u32).clamp(1, REC_MAX_W))
        .collect();
    let maxw = *widths.iter().max().unwrap_or(&1) as usize;
    let plane = REC_H as usize * maxw;
    let mut data = vec![0f32; crops.len() * 3 * plane];
    for (k, (b, &cw)) in crops.iter().zip(&widths).enumerate() {
        let crop = image::imageops::crop_imm(img, b[0], b[1], b[2], b[3]).to_image();
        let crop = resize(&crop, cw, REC_H, FilterType::Triangle);
        for (x, y, px) in crop.enumerate_pixels() {
            for c in 0..3 {
                data[(k * 3 + c) * plane + y as usize * maxw + x as usize] = norm(px[c]);
            }
        }
    }
    ([crops.len(), 3, REC_H as usize, maxw], data)
}

/// The character table lives in the recogniser's metadata: blank, the listed characters, then a space.
pub fn dictionary(rec: &Session) -> Result<Vec<String>, OcrError> {
    let meta = rec.metadata()?;
    let chars = meta
        .custom("character")
        .ok_or_else(|| OcrError::Ort("recogniser has no character table".into()))?;
    let mut d = vec![String::new()];
    d.extend(chars.split('\n').map(str::to_string));
    d.push(" ".into());
    Ok(d)
}

/// Greedy CTC: best class per step, repeats collapsed, blanks dropped. The score is the mean kept probability.
pub fn ctc(logits: &[f32], t: usize, c: usize, dict: &[String]) -> (String, f32) {
    let (mut text, mut sum, mut n, mut last) = (String::new(), 0f32, 0u32, 0usize);
    for step in 0..t {
        let row = &logits[step * c..(step + 1) * c];
        let (best, &p) = row
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        if best != 0 && best != last {
            if let Some(s) = dict.get(best) {
                text.push_str(s);
                sum += p;
                n += 1;
            }
        }
        last = best;
    }
    (text, if n == 0 { 0.0 } else { sum / n as f32 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_collapses_repeats_and_drops_blanks() {
        let dict: Vec<String> = ["", "a", "b"].iter().map(|s| s.to_string()).collect();
        // steps: a a blank a b  -> "aab"
        let rows = [
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let flat: Vec<f32> = rows.iter().flatten().copied().collect();
        assert_eq!(ctc(&flat, 5, 3, &dict), ("aab".to_string(), 1.0));
    }

    #[test]
    fn a_long_line_keeps_its_aspect_ratio_in_the_recogniser_input() {
        let img = RgbImage::new(600, 60);
        let (shape, _) = rec_batch(&img, &[[0, 0, 471, 25], [0, 0, 60, 20]]);
        // 471x25 at height 48 is 905 wide: it must not be squeezed to 320
        assert_eq!(shape, [2, 3, 48, 905]);
    }

    #[test]
    fn a_blob_becomes_one_unclipped_box() {
        let (w, h) = (64, 64);
        let mut p = vec![0f32; w * h];
        for y in 20..30 {
            for x in 10..50 {
                p[y * w + x] = 0.9;
            }
        }
        let b = boxes(&p, w, h, 1.0, 1.0, 64, 64);
        assert_eq!(b.len(), 1);
        let [x, y, bw, bh] = b[0];
        assert!(x < 10 && y < 20 && x + bw > 50 && y + bh > 30);
    }

    #[test]
    fn faint_or_tiny_blobs_are_dropped() {
        let (w, h) = (32, 32);
        let mut p = vec![0f32; w * h];
        p[5 * w + 5] = 0.9; // one pixel
        for x in 10..30 {
            p[15 * w + x] = 0.35; // above threshold, below the box score
            p[16 * w + x] = 0.35;
            p[17 * w + x] = 0.35;
        }
        assert!(boxes(&p, w, h, 1.0, 1.0, 32, 32).is_empty());
    }
}
