// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Raw 32-bit screen buffers to the JPEG frame the model sees; shared by the Linux backends.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;

use crate::computer::{ComputerError, Frame};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixFmt {
    Bgrx,
    #[cfg_attr(not(feature = "wayland"), allow(dead_code))] // only PipeWire hands out RGBx
    Rgbx,
}

pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub fmt: PixFmt,
    pub data: Vec<u8>,
}

pub fn encode(raw: &RawFrame, logical: Option<(u32, u32)>) -> Result<Frame, ComputerError> {
    let (w, h) = (raw.width as usize, raw.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in 0..h {
        let line = raw
            .data
            .get(row * raw.stride..row * raw.stride + w * 4)
            .ok_or_else(|| ComputerError::Backend("short frame buffer".into()))?;
        for px in line.as_chunks::<4>().0 {
            match raw.fmt {
                PixFmt::Bgrx => rgb.extend_from_slice(&[px[2], px[1], px[0]]),
                PixFmt::Rgbx => rgb.extend_from_slice(&[px[0], px[1], px[2]]),
            }
        }
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), 80)
        .encode(&rgb, raw.width, raw.height, ExtendedColorType::Rgb8)
        .map_err(|e| ComputerError::Backend(e.to_string()))?;
    let (screen_width, screen_height) = logical.unwrap_or((raw.width, raw.height));
    Ok(Frame {
        jpeg,
        width: raw.width,
        height: raw.height,
        screen_width,
        screen_height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_bgrx_to_jpeg_with_logical_size() {
        let raw = RawFrame {
            width: 2,
            height: 2,
            stride: 8,
            fmt: PixFmt::Bgrx,
            data: vec![0; 16],
        };
        let f = encode(&raw, Some((4, 4))).unwrap();
        assert_eq!((f.width, f.height, f.screen_width), (2, 2, 4));
        assert_eq!(&f.jpeg[..2], &[0xff, 0xd8]);
    }
}
