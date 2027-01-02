// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Text on the screen, found on the CPU: a PP-OCRv4 detector and recogniser (RapidOCR's ONNX exports, Apache-2.0) run
//! through ONNX Runtime. Screens are upright, so there is no angle classifier. See ADR-0009.

mod decode;
mod detect;
mod merge;
mod models;
pub mod tree;

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use kilat_core::perceive::{Element, Perceiver, Raw, RawBox};
use kilat_core::Frame;
use ort::session::Session;
use ort::value::Tensor;

pub use detect::{annotate, Detection, Detector};
pub use merge::compose;
pub use models::{ensure_detector, ensure_models, models_dir, Models};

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

/// One ONNX Runtime environment for the process, shared by every session. `low_memory` turns off the CPU arena and
/// memory-pattern planning: a slower start and a much smaller peak, which the 200 MB detector needs.
pub(crate) fn open(path: &Path, threads: usize, low_memory: bool) -> Result<Session, OcrError> {
    static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
    let env = ENV
        .get_or_init(|| ort::init().build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| OcrError::Ort(e.clone()))?;
    let mut b = Session::builder(env)?.with_intra_threads(threads)?;
    if low_memory {
        b = b
            .with_memory_pattern(false)?
            .with_execution_providers([ort::ep::CPU::default()
                .with_arena_allocator(false)
                .build()])?;
    }
    Ok(b.commit_from_file(path)?)
}

pub fn decode_image(bytes: &[u8]) -> Result<image::RgbImage, OcrError> {
    Ok(image::load_from_memory(bytes)
        .map_err(|e| OcrError::Image(e.to_string()))?
        .to_rgb8())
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
        let rec = open(rec, threads, false)?;
        let dict = decode::dictionary(&rec)?;
        Ok(Self {
            det: Mutex::new(open(det, threads, false)?),
            rec: Mutex::new(rec),
            dict,
        })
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
                region: String::new(),
                bounds: b.bounds,
            })
            .collect()
    }
}

/// Everything Kilat can read off a screen without a model: text and controls, merged into one element list.
pub struct Screen {
    ocr: Ocr,
    detector: Detector,
    tree: Option<Box<dyn tree::TreeSource>>,
}

impl Screen {
    /// Loads both models, fetching them on first use. With a `tree` source, what the platform's accessibility tree can
    /// confirm on screen replaces the OCR and detector guesses.
    pub fn load(threads: usize, tree: Option<Box<dyn tree::TreeSource>>) -> Result<Self, OcrError> {
        give_memory_back();
        Ok(Self {
            ocr: Ocr::load(threads)?,
            detector: Detector::load(threads)?,
            tree,
        })
    }
}

/// One `Screen` for the whole process: the daemon keeps finished sessions around, and two copies of both models would
/// cost about 3 GB. The first call loads it; later calls share it (their `threads` is ignored).
pub fn shared_screen(
    threads: usize,
    tree: Option<Box<dyn tree::TreeSource>>,
) -> Result<SharedScreen, OcrError> {
    static SCREEN: Mutex<Option<std::sync::Arc<Screen>>> = Mutex::new(None);
    let mut slot = SCREEN.lock().unwrap();
    if slot.is_none() {
        *slot = Some(std::sync::Arc::new(Screen::load(threads, tree)?));
    }
    Ok(SharedScreen(slot.clone().unwrap()))
}

pub struct SharedScreen(std::sync::Arc<Screen>);

impl Perceiver for SharedScreen {
    fn observe(&self, frame: &Frame) -> Vec<Element> {
        self.0.observe(frame)
    }

    fn observe_raw(&self, frame: &Frame) -> (Vec<Element>, Option<Raw>) {
        self.0.observe_raw(frame)
    }
}

impl Perceiver for Screen {
    fn observe(&self, frame: &Frame) -> Vec<Element> {
        self.observe_raw(frame).0
    }

    fn observe_raw(&self, frame: &Frame) -> (Vec<Element>, Option<Raw>) {
        let rss_before = rss_mb();
        let Ok(img) = decode_image(&frame.jpeg) else {
            return (Vec::new(), None);
        };
        let t = std::time::Instant::now();
        let texts = self.ocr.read(&img).unwrap_or_default();
        let ocr_ms = t.elapsed().as_millis() as u64;
        let t = std::time::Instant::now();
        let icons = self.detector.detect(&img).unwrap_or_default();
        let detect_ms = t.elapsed().as_millis() as u64;
        let mut elements = compose(&texts, &icons, img.width(), img.height());
        let t = std::time::Instant::now();
        let tree_nodes = self.tree.as_ref().and_then(|s| s.read()).map(|tr| {
            let n = tr.nodes.len();
            elements = tree::merge_tree(&tr, std::mem::take(&mut elements));
            n
        });
        let tree_ms = t.elapsed().as_millis() as u64;
        let raw = Raw {
            ocr: texts
                .iter()
                .map(|b| RawBox {
                    text: b.text.clone(),
                    score: b.score,
                    bounds: b.bounds,
                })
                .collect(),
            detector: icons
                .iter()
                .map(|d| RawBox {
                    text: String::new(),
                    score: d.score,
                    bounds: d.bounds,
                })
                .collect(),
            ocr_ms,
            detect_ms,
            tree_ms,
            tree_nodes,
            rss_mb: [rss_before, rss_mb()],
        };
        give_memory_back();
        (elements, Some(raw))
    }
}

/// Resident memory of this process in MB, or 0 where /proc is not there.
fn rss_mb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            let line = s.lines().find(|l| l.starts_with("VmRSS:"))?;
            line.split_whitespace().nth(1)?.parse::<u64>().ok()
        })
        .map_or(0, |kb| kb / 1024)
}

/// Perception runs on a different blocking-pool thread each step, and glibc gives every thread its own malloc arena, which
/// keeps what it freed: the daemon grew to 3 GB over ten steps. Two arenas and a trim after each frame hold it near 1 GB.
fn give_memory_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: plain glibc calls with no pointers.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        libc::malloc_trim(0);
    }
}
