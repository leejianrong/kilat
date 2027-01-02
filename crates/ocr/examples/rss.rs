// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0
//! Throwaway: peak memory of one Screen over many frames. `cargo run --release -p kilat-ocr --example rss -- IMG...`
use kilat_core::perceive::Perceiver;
fn rss() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|l| l.starts_with("VmRSS"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u64>()
        .unwrap()
        / 1024
}
fn main() {
    let s = kilat_ocr::Screen::load(4, None).unwrap();
    println!("loaded: {} MB", rss());
    for round in 0..3 {
        for p in std::env::args().skip(1) {
            let jpeg = std::fs::read(&p).unwrap();
            let f = kilat_core::Frame {
                jpeg,
                width: 1280,
                height: 800,
                screen_width: 1280,
                screen_height: 800,
            };
            let t = std::time::Instant::now();
            let n = s.observe(&f).len();
            println!(
                "round {round} {} -> {n} elements, {} ms, {} MB",
                p.rsplit('/').next().unwrap(),
                t.elapsed().as_millis(),
                rss()
            );
        }
    }
}
