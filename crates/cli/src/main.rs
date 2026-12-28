// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use kilat_core::{Computer, InputAction, MouseButton};

#[derive(Parser)]
#[command(name = "kilat", version, about = "Open computer-use agent")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Capture one frame, and optionally click and type, to diagnose the backend.
    Probe {
        /// Where to write the captured JPEG.
        #[arg(long, default_value = "probe.jpg")]
        out: PathBuf,
        /// Also click at X,Y (in frame pixels) and type this text. Moves your real pointer.
        #[arg(long, num_args = 3, value_names = ["X", "Y", "TEXT"])]
        act: Option<Vec<String>>,
    },
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("kilat")
}

#[cfg(target_os = "linux")]
async fn probe(out: PathBuf, act: Option<Vec<String>>) -> Result<(), String> {
    use kilat_core::backends::gnome_wayland::GnomeWayland;
    use kilat_core::geometry::Scale;
    use std::os::unix::fs::PermissionsExt;

    if std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "x11") {
        return Err("this is an X11 session and only the GNOME Wayland backend exists so far (X11 is slice V5)".into());
    }

    let token_path = config_dir().join("portal-token");
    let token = std::fs::read_to_string(&token_path)
        .ok()
        .map(|s| s.trim().to_owned());
    if token.is_some() {
        eprintln!("using saved portal token (no dialog expected)");
    } else {
        eprintln!("no saved portal token: expect a consent dialog");
    }
    let mut pc = GnomeWayland::open(token.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    if let Some(t) = pc.restore_token() {
        std::fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
        std::fs::write(&token_path, t).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    let frame = pc.capture().await.map_err(|e| e.to_string())?;
    std::fs::write(&out, &frame.jpeg).map_err(|e| e.to_string())?;
    eprintln!(
        "captured {}x{} (logical {}x{}), {} bytes -> {}",
        frame.width,
        frame.height,
        frame.screen_width,
        frame.screen_height,
        frame.jpeg.len(),
        out.display()
    );
    if let Some(a) = act {
        let x: u32 = a[0].parse().map_err(|_| "X must be a number")?;
        let y: u32 = a[1].parse().map_err(|_| "Y must be a number")?;
        let scale = Scale {
            frame_w: frame.width,
            frame_h: frame.height,
            screen_w: frame.screen_width,
            screen_h: frame.screen_height,
        };
        let (sx, sy) = scale
            .to_screen(x, y)
            .ok_or("click point is outside the frame")?;
        pc.perform(&InputAction::Click {
            x: sx,
            y: sy,
            button: MouseButton::Left,
            count: 1,
        })
        .await
        .map_err(|e| e.to_string())?;
        pc.perform(&InputAction::TypeText(a[2].clone()))
            .await
            .map_err(|e| e.to_string())?;
        eprintln!(
            "clicked ({sx},{sy}) and typed {} chars",
            a[2].chars().count()
        );
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
async fn probe(_: PathBuf, _: Option<Vec<String>>) -> Result<(), String> {
    Err("no backend for this OS yet".into())
}

#[tokio::main]
async fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Probe { out, act } => match probe(out, act).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("probe failed: {e}");
                ExitCode::from(1)
            }
        },
    }
}
