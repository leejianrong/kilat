// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The two ONNX files, fetched on first use into `~/.local/share/kilat/models` and checked against the hashes in NOTICE.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::OcrError;

const BASE: &str = "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4";
const DET: (&str, &str) = (
    "ch_PP-OCRv4_det_infer.onnx",
    "d2a7720d45a54257208b1e13e36a8479894cb74155a5efe29462512d42f49da9",
);
const REC: (&str, &str) = (
    "ch_PP-OCRv4_rec_infer.onnx",
    "48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b",
);

/// The detector is our own ONNX export of OmniParser's MIT `icon_detect_v3` (bench/export_omniparser.py, 800 px). It is
/// not hosted anywhere yet, so it is looked up in the models folder, checked by hash, and never downloaded.
const DETECTOR: (&str, &str) = (
    "icon_detect_v3_800.onnx",
    "0a6b877803437a9c574bdf57b1d1e3ba0588ba33c1d649cb5520fca4cec67f4c",
);

pub struct Models {
    pub det: PathBuf,
    pub rec: PathBuf,
}

/// `KILAT_MODELS_DIR`, else `$XDG_DATA_HOME/kilat/models`, else `~/.local/share/kilat/models`.
pub fn models_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("KILAT_MODELS_DIR") {
        return d.into();
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    data.join("kilat/models")
}

pub fn ensure_models() -> Result<Models, OcrError> {
    let dir = models_dir();
    fs::create_dir_all(&dir).map_err(|e| OcrError::Models(e.to_string()))?;
    Ok(Models {
        det: ensure(&dir, DET)?,
        rec: ensure(&dir, REC)?,
    })
}

pub fn ensure_detector() -> Result<PathBuf, OcrError> {
    let (name, want) = DETECTOR;
    let path = models_dir().join(name);
    if path.exists() && sha256(&path)? == want {
        return Ok(path);
    }
    Err(OcrError::Models(format!(
        "{} is missing or does not match sha256 {want}. Export it with bench/export_omniparser.py 800 and copy it there.",
        path.display()
    )))
}

fn ensure(dir: &Path, (name, want): (&str, &str)) -> Result<PathBuf, OcrError> {
    let path = dir.join(name);
    if path.exists() && sha256(&path)? == want {
        return Ok(path);
    }
    let url = format!("{BASE}/{name}");
    eprintln!("kilat: fetching {url}");
    let bytes = reqwest::blocking::get(&url)
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.bytes())
        .map_err(|e| OcrError::Models(format!("{url}: {e}")))?;
    let got = format!("{:x}", Sha256::digest(&bytes));
    if got != want {
        return Err(OcrError::Models(format!(
            "{name}: sha256 {got}, expected {want}"
        )));
    }
    let tmp = path.with_extension("part");
    fs::write(&tmp, &bytes)
        .and_then(|()| fs::rename(&tmp, &path))
        .map_err(|e| OcrError::Models(e.to_string()))?;
    Ok(path)
}

fn sha256(p: &Path) -> Result<String, OcrError> {
    let mut f = fs::File::open(p).map_err(|e| OcrError::Models(e.to_string()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| OcrError::Models(e.to_string()))?;
        if n == 0 {
            return Ok(format!("{:x}", h.finalize()));
        }
        h.update(&buf[..n]);
    }
}
