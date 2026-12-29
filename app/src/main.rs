// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running the Kilat app");
}
