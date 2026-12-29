// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};

mod control;
mod daemon;
mod eval;
mod report;
use daemon::{Limits, RunRequest};
use kilat_core::{
    Action, Computer, Confirmer, Event, Halt, InputAction, MouseButton, OpenAiProvider, Proposal,
};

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
    /// Do a task on this computer with a vision model. Moves the real pointer and types.
    ///
    /// The API key is read from KILAT_API_KEY, never from an argument. Exit codes: 0 done, 1 failed,
    /// 3 out of steps or time.
    Run {
        /// What to do, in plain words.
        task: String,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Write a self-contained HTML page for a session: task, outcome, and each step's screenshot, intent and action.
    ///
    /// SESSION is a session directory or id; the default is the newest. Prints the page's path.
    Report {
        session: Option<String>,
        /// Where to write the page (default: report.html inside the session directory).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Serve the local API on a Unix socket (a UI or `kilat run` is a client of it). One active session at a time.
    ///
    /// The model's API key comes from KILAT_API_KEY in the daemon's environment, never over the socket.
    Daemon,
    /// End the active `kilat run` (it exits with code 2). Never goes through the model.
    Stop,
    /// Bind a GNOME keyboard shortcut to `kilat stop`. This changes your desktop settings.
    InstallShortcut {
        #[arg(long, default_value = "<Ctrl><Alt>k")]
        binding: String,
    },
    /// Run every task in a suite file and print a pass/fail table. Moves the real pointer and types.
    ///
    /// The suite is a JSON array of {"id", "task", "setup" (optional shell command), "check" (shell command,
    /// exit 0 means pass)}. Exits 0 if the pass rate reaches --target, else 1.
    Eval {
        suite: PathBuf,
        /// Pass rate needed for exit 0.
        #[arg(long, default_value_t = 0.7)]
        target: f64,
        #[command(flatten)]
        model: ModelArgs,
    },
}

#[derive(clap::Args)]
struct ModelArgs {
    /// OpenAI-compatible endpoint up to the version segment (Ollama: http://localhost:11434/v1).
    #[arg(
        long,
        env = "KILAT_BASE_URL",
        default_value = "https://api.openai.com/v1"
    )]
    base_url: String,
    #[arg(long, env = "KILAT_MODEL")]
    model: String,
    /// The model has no tool calling: ask for the action as JSON text instead.
    #[arg(long)]
    no_tools: bool,
    #[command(flatten)]
    limits: Limits,
}

impl ModelArgs {
    fn request(&self, task: &str) -> RunRequest {
        RunRequest {
            task: task.to_owned(),
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            no_tools: self.no_tools,
            limits: self.limits.clone(),
        }
    }
}

pub(crate) fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("kilat")
}

fn describe(e: &Event) -> String {
    match e {
        Event::Acted { step, proposal } => match &proposal.action {
            Action::Done { summary } => format!("{step:>2}. done: {summary}"),
            Action::Fail { reason } => format!("{step:>2}. gave up: {reason}"),
            a => format!(
                "{step:>2}. {} {}",
                proposal.intent,
                serde_json::to_string(a).unwrap_or_default()
            ),
        },
        Event::Confirming { step, reason, .. } => format!("{step:>2}. held: {reason}"),
        Event::Answered { step, allowed } => {
            format!("{step:>2}. {}", if *allowed { "allowed" } else { "denied" })
        }
        Event::Captured { step, .. } => format!("{step:>2}. captured"),
        Event::Invalid { step, problem, .. } => format!("{step:>2}. invalid reply: {problem}"),
        Event::Halted { step, halt } => match halt {
            Halt::Stopped => format!("{step:>2}. stopped"),
            Halt::StepBudget => format!("{step:>2}. out of steps"),
            Halt::TimeBudget => format!("{step:>2}. out of time"),
            Halt::Failed(why) => format!("{step:>2}. failed: {why}"),
            Halt::Done(_) => format!("{step:>2}. finished"),
        },
    }
}

/// Asks on the terminal. Anything but y or yes, including no answer in time, is a no.
struct Terminal;

impl Confirmer for Terminal {
    async fn confirm(&self, proposal: &Proposal, reason: &str) -> bool {
        use tokio::io::AsyncBufReadExt;
        eprintln!(
            "\nAllow this? {} ({reason})\n  {}\n[y/N] ",
            proposal.intent,
            serde_json::to_string(&proposal.action).unwrap_or_default()
        );
        let mut line = String::new();
        let read = tokio::io::BufReader::new(tokio::io::stdin())
            .read_line(&mut line)
            .await;
        read.is_ok() && matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
    }
}

/// Runs one task and writes its trace and screenshots under `sessions/<id>`. `on_event` sees every event as well.
async fn run_task<C: Computer, F: Confirmer>(
    pc: &mut C,
    req: &RunRequest,
    id: &str,
    confirmer: &F,
    stop: &tokio::sync::Notify,
    mut on_event: impl FnMut(&Event),
) -> Result<kilat_core::Outcome, String> {
    let cfg = req.config();
    let provider = OpenAiProvider::new(cfg.clone()).map_err(|e| e.to_string())?;
    let dir = state_dir().join("sessions").join(id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("trace.jsonl");
    let mut trace = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let header = serde_json::json!({"task": req.task, "model": cfg.model, "base_url": cfg.base_url, "started_ms": id.parse::<u128>().unwrap_or(0)});
    writeln!(trace, "{header}").map_err(|e| e.to_string())?;
    eprintln!("trace: {}", path.display());

    Ok(kilat_core::run(
        pc,
        &provider,
        confirmer,
        stop,
        &req.task,
        req.budget(),
        |e| {
            if let Event::Captured { step, jpeg } = e {
                let _ = std::fs::write(dir.join(format!("step-{step}.jpg")), jpeg);
            }
            if let Ok(line) = serde_json::to_string(e) {
                let _ = writeln!(trace, "{line}");
            }
            on_event(e);
        },
    )
    .await)
}

fn new_session_id() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
        .to_string()
}

/// Terminal observer: one line per step on stderr.
fn print_event(e: &Event) {
    if !matches!(e, Event::Captured { .. }) {
        eprintln!("{}", describe(e));
    }
}

#[cfg(target_os = "linux")]
async fn run(task: String, args: ModelArgs) -> Result<i32, String> {
    let _lock = control::Lock::acquire()?;
    let stop = control::stop_signal()?;
    let mut pc = open_computer().await?;
    let outcome = run_task(
        &mut pc,
        &args.request(&task),
        &new_session_id(),
        &Terminal,
        &stop,
        print_event,
    )
    .await?;
    if let Halt::Done(summary) = &outcome.halt {
        println!("{summary}");
    }
    Ok(outcome.halt.exit_code())
}

/// Opens the computer for each session and closes it after, so the screen-share indicator is off between runs.
#[cfg(target_os = "linux")]
struct Real;

#[cfg(target_os = "linux")]
impl daemon::Launch for Real {
    fn launch(&self, req: RunRequest, s: std::sync::Arc<daemon::Session>) -> daemon::Job {
        Box::pin(async move {
            let fail = |why: String| {
                s.record(&Event::Halted {
                    step: 0,
                    halt: Halt::Failed(why),
                })
            };
            let mut pc = match open_computer().await {
                Ok(pc) => pc,
                Err(e) => return fail(e),
            };
            let ask = daemon::Ask(s.clone());
            if let Err(e) =
                run_task(&mut pc, &req, &s.id, &ask, s.stop_signal(), |e| s.record(e)).await
            {
                fail(e);
            }
        })
    }
}

#[cfg(target_os = "linux")]
async fn serve() -> Result<(), String> {
    daemon::serve(&daemon::socket_path(), Real).await
}

#[cfg(not(target_os = "linux"))]
async fn serve() -> Result<(), String> {
    Err("no backend for this OS yet".into())
}

#[cfg(target_os = "linux")]
async fn eval(suite: PathBuf, target: f64, args: ModelArgs) -> Result<i32, String> {
    let tasks = eval::load(&suite)?;
    let _lock = control::Lock::acquire()?;
    let stop = control::stop_signal()?;
    let mut pc = open_computer().await?;
    let mut results = Vec::new();
    for t in &tasks {
        eprintln!("== {}", t.id);
        eval::shell(t.setup.as_deref().unwrap_or("true"))?;
        let outcome = run_task(
            &mut pc,
            &args.request(&t.task),
            &new_session_id(),
            &Terminal,
            &stop,
            print_event,
        )
        .await?;
        if outcome.halt == Halt::Stopped {
            eprintln!("stopped: the remaining tasks were not run");
            return Ok(outcome.halt.exit_code());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        let passed = eval::shell(&t.check)?;
        results.push(eval::Result {
            id: t.id.clone(),
            passed,
            halt: outcome.halt,
            steps: outcome.steps,
        });
    }
    print!("{}", eval::table(&args.model, &results));
    Ok(i32::from(eval::pass_rate(&results) < target))
}

#[cfg(not(target_os = "linux"))]
async fn run(_: String, _: ModelArgs) -> Result<i32, String> {
    Err("no backend for this OS yet".into())
}

#[cfg(not(target_os = "linux"))]
async fn eval(_: PathBuf, _: f64, _: ModelArgs) -> Result<i32, String> {
    Err("no backend for this OS yet".into())
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("kilat")
}

#[cfg(target_os = "linux")]
async fn open_computer() -> Result<kilat_core::backends::gnome_wayland::GnomeWayland, String> {
    use kilat_core::backends::gnome_wayland::GnomeWayland;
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
    let pc = GnomeWayland::open(token.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    if let Some(t) = pc.restore_token() {
        std::fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
        std::fs::write(&token_path, t).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    Ok(pc)
}

#[cfg(target_os = "linux")]
async fn probe(out: PathBuf, act: Option<Vec<String>>) -> Result<(), String> {
    use kilat_core::geometry::Scale;

    let mut pc = open_computer().await?;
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
        Command::Report { session, out } => finish(
            "report",
            report::find_session(&state_dir(), session.as_deref())
                .and_then(|dir| report::write(&dir, out))
                .map(|p| println!("{}", p.display()))
                .map(|()| 0),
        ),
        Command::Daemon => finish("daemon", serve().await.map(|()| 0)),
        Command::Stop => finish(
            "stop",
            control::stop()
                .map(|pid| eprintln!("stop sent to kilat run (pid {pid})"))
                .map(|()| 0),
        ),
        Command::InstallShortcut { binding } => finish(
            "install-shortcut",
            control::install_shortcut(&binding)
                .map(|()| eprintln!("{binding} now runs `kilat stop`"))
                .map(|()| 0),
        ),
        Command::Run { task, model } => finish("run", run(task, model).await),
        Command::Eval {
            suite,
            target,
            model,
        } => finish("eval", eval(suite, target, model).await),
    }
}

fn finish(what: &str, result: Result<i32, String>) -> ExitCode {
    match result {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("{what} failed: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_lines_name_the_outcome() {
        let click = Proposal {
            intent: "open it".into(),
            risk: kilat_core::Risk::None,
            action: Action::Click {
                x: 1,
                y: 2,
                button: MouseButton::Left,
                double: false,
            },
        };
        let line = describe(&Event::Acted {
            step: 3,
            proposal: click,
        });
        assert!(
            line.starts_with(" 3. open it {\"action\":\"click\""),
            "{line}"
        );
        assert_eq!(
            describe(&Event::Halted {
                step: 4,
                halt: Halt::StepBudget
            }),
            " 4. out of steps"
        );
    }
}
