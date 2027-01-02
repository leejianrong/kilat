// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Text on the screen, found on the CPU: a PP-OCRv4 detector and recogniser (RapidOCR's ONNX exports, Apache-2.0) run
//! through ONNX Runtime. Screens are upright, so there is no angle classifier. See ADR-0009.

mod decode;
mod models;

use std::path::Path;
use std::sync::Mutex;

use kilat_core::perceive::{Element, Perceiver};
use kilat_core::Frame;
use ort::session::Session;
use ort::value::Tensor;

pub use models::{ensure_models, models_dir, Models};

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("model download or check failed: {0}")]
    Models(String),
    #[error("onnx runtime: {0}")]
    Ort(String),
    #[error("image: {0}")]
    Image(String),
}

impl<R> From<ort::Error<R>> for OcrError {
    fn from(e: ort::Error<R>) -> Self {
        Self::Ort(e.to_string())
    }
}

/// One recognised line of text, in frame pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBox {
    pub text: String,
    pub score: f32,
    /// x, y, width, height.
    pub bounds: [u32; 4],
}

pub struct Ocr {
    det: Mutex<Session>,
    rec: Mutex<Session>,
    dict: Vec<String>,
}

impl Ocr {
    /// Loads the models, fetching them on first use. `threads` is the ONNX Runtime intra-op thread count.
    pub fn load(threads: usize) -> Result<Self, OcrError> {
        let m = ensure_models()?;
        Self::from_files(&m.det, &m.rec, threads)
    }

    pub fn from_files(det: &Path, rec: &Path, threads: usize) -> Result<Self, OcrError> {
        let env = ort::init().build()?;
        let open = |p: &Path| -> Result<Session, OcrError> {
            Ok(Session::builder(&env)?
                .with_intra_threads(threads)?
                .commit_from_file(p)?)
        };
        let rec = open(rec)?;
        let dict = decode::dictionary(&rec)?;
        Ok(Self {
            det: Mutex::new(open(det)?),
            rec: Mutex::new(rec),
            dict,
        })
    }

    pub fn read_png(&self, png: &[u8]) -> Result<Vec<TextBox>, OcrError> {
        let img = image::load_from_memory(png).map_err(|e| OcrError::Image(e.to_string()))?;
        self.read(&img.to_rgb8())
    }

    pub fn read(&self, img: &image::RgbImage) -> Result<Vec<TextBox>, OcrError> {
        let boxes = self.detect(img)?;
        let mut out = Vec::new();
        // Crops sorted by width so a batch pads little.
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        order.sort_by_key(|&i| boxes[i][2] * 1000 / boxes[i][3].max(1));
        for chunk in order.chunks(decode::REC_BATCH) {
            let crops: Vec<_> = chunk.iter().map(|&i| boxes[i]).collect();
            let (shape, data) = decode::rec_batch(img, &crops);
            let mut rec = self.rec.lock().unwrap();
            let name = rec.inputs()[0].name().to_string();
            let res = rec.run(ort::inputs![name => Tensor::from_array((shape, data))?])?;
            let (sh, logits) = res[0].try_extract_tensor::<f32>()?;
            let (t, c) = (sh[1] as usize, sh[2] as usize);
            for (k, &i) in chunk.iter().enumerate() {
                let (text, score) =
                    decode::ctc(&logits[k * t * c..(k + 1) * t * c], t, c, &self.dict);
                if !text.trim().is_empty() && score >= decode::MIN_TEXT_SCORE {
                    out.push(TextBox {
                        text,
                        score,
                        bounds: boxes[i],
                    });
                }
            }
        }
        out.sort_by_key(|b| (b.bounds[1] / 10, b.bounds[0]));
        Ok(out)
    }

    /// Text regions as x, y, w, h in image pixels.
    fn detect(&self, img: &image::RgbImage) -> Result<Vec<[u32; 4]>, OcrError> {
        let (input, (w, h), (sx, sy)) = decode::det_input(img);
        let mut det = self.det.lock().unwrap();
        let name = det.inputs()[0].name().to_string();
        let res = det.run(ort::inputs![name => Tensor::from_array(([1usize, 3, h, w], input))?])?;
        let (_, prob) = res[0].try_extract_tensor::<f32>()?;
        Ok(decode::boxes(prob, w, h, sx, sy, img.width(), img.height()))
    }
}

impl Perceiver for Ocr {
    fn observe(&self, frame: &Frame) -> Vec<Element> {
        let Ok(img) = image::load_from_memory(&frame.jpeg) else {
            return Vec::new();
        };
        let Ok(boxes) = self.read(&img.to_rgb8()) else {
            return Vec::new();
        };
        boxes
            .into_iter()
            .map(|b| Element {
                id: 0,
                role: "text".into(),
                name: b.text,
                state: String::new(),
                bounds: b.bounds,
            })
            .collect()
    }
}
