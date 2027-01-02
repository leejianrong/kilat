// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

// The real backends exist on Linux only so far, so on other systems the daemon, the loop and their helpers are
// compiled and tested but not yet reachable from a command. Remove this when the Windows backend lands (KIL-38).
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};

mod client;
mod control;
mod daemon;
mod dash;
mod eval;
mod fence;
mod report;
mod settings;
mod transport;
use daemon::{Limits, RunRequest};
use kilat_core::{
    Action, Computer, Confirmer, Event, Halt, InputAction, MouseButton, OpenAiProvider,
};

#[derive(Parser)]
#[command(name = "kilat", version = env!("KILAT_VERSION"), about = "Open computer-use agent")]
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
        /// Also drag from X1,Y1 to X2,Y2 (in frame pixels), after any click. Moves your real pointer.
        #[arg(long, num_args = 4, value_names = ["X1", "Y1", "X2", "Y2"])]
        drag: Option<Vec<u32>>,
    },
    /// Do a task on this computer with a vision model. Moves the real pointer and types.
    ///
    /// The endpoint and model default to `kilat settings`. The API key comes from the keyring (or KILAT_API_KEY in the
    /// daemon's environment), never from an argument. Exit codes: 0 done, 1 failed,
    /// 3 out of steps or time.
    Run {
        /// What to do, in plain words.
        task: String,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Read the text in a screenshot on the CPU and print each line with its box. The models download on first use.
    Perceive {
        /// A PNG or JPEG.
        image: PathBuf,
        /// Only the raw text lines (PP-OCR). With neither --ocr nor --detect you get the merged region map and list.
        #[arg(long)]
        ocr: bool,
        /// Only the raw controls without text (icon_detect_v3).
        #[arg(long)]
        detect: bool,
        /// Where the image with boxes (and ids, in the merged view) is written.
        #[arg(long, default_value = "detect.png")]
        out: PathBuf,
        /// ONNX Runtime threads.
        #[arg(long, default_value_t = 4)]
        threads: usize,
        /// Rows of the merged list to print (the model sees 40).
        #[arg(long, default_value_t = 40)]
        rows: usize,
        /// Print JSON instead of one line per box.
        #[arg(long)]
        json: bool,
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
    /// Serve a local page to watch runs live, replay finished ones and compare versions (read-only, 127.0.0.1).
    Dash {
        /// The folder holding `haiku/` and `runs/`.
        #[arg(long, default_value = "dist")]
        root: PathBuf,
        #[arg(long, default_value_t = 8787)]
        port: u16,
    },
    /// Serve the local API on a Unix socket (a UI or `kilat run` is a client of it). One active session at a time.
    ///
    /// The model's API key comes from KILAT_API_KEY in the daemon's environment or the keyring, never over the socket.
    Daemon,
    /// End the active `kilat run` (it exits with code 2). Never goes through the model.
    Stop,
    /// Bind a GNOME keyboard shortcut to `kilat stop`. This changes your desktop settings.
    InstallShortcut {
        #[arg(long, default_value = "<Ctrl><Alt>k")]
        binding: String,
    },
    /// Show or change the saved model settings and the API key (kept in the system keyring, never in a file).
    Settings {
        #[command(subcommand)]
        action: Option<SettingsCmd>,
    },
    /// Run every task in a suite file and print a pass/fail table. Moves the real pointer and types.
    ///
    /// The suite is a JSON array of {"id", "task", "setup" (optional shell command), "check" (shell command,
    /// exit 0 means pass), "approve" (optional, say yes to every held action)}. The check sees how the run ended in
    /// KILAT_HALT, KILAT_SUMMARY (the final answer), KILAT_HELD, KILAT_APPROVED and KILAT_DENIED. Exits 0 if the pass
    /// rate reaches --target, else 1.
    Eval {
        suite: PathBuf,
        /// Pass rate needed for exit 0.
        #[arg(long, default_value_t = 0.7)]
        target: f64,
        /// Nobody is there to answer: say yes to held actions the model rated none or low risk (the rest stay denied).
        #[arg(long)]
        approve_low_risk: bool,
        /// Run the whole suite this many times and report passes per task.
        #[arg(long, default_value_t = 1)]
        repeat: u32,
        /// Also write every result to this file as JSON.
        #[arg(long)]
        json: Option<PathBuf>,
        /// Run only the tasks whose id starts with one of these (comma separated), e.g. `--only h5,x4`.
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
        /// After each task, ask the model what was unclear or missing; the answer goes into the JSON and the trace.
        #[arg(long)]
        debrief: bool,
        #[command(flatten)]
        model: ModelArgs,
    },
}

#[derive(Subcommand)]
enum SettingsCmd {
    /// Save the endpoint, model or tool-call mode used when `kilat run` is given none.
    Set {
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        model: Option<String>,
        /// true if the model has no tool calling (the action then comes back as JSON text).
        #[arg(long)]
        no_tools: Option<bool>,
    },
    /// Remember how a model has to be talked to; it applies whenever that model runs.
    Profile {
        model: String,
        /// true if it answers with coordinates on a 1000x1000 grid (Qwen-VL).
        #[arg(long)]
        relative_coords: Option<bool>,
        #[arg(long)]
        no_tools: Option<bool>,
        /// US dollars per million input tokens, to show and cap the cost of a task.
        #[arg(long)]
        price_in: Option<f64>,
        /// US dollars per million output tokens.
        #[arg(long)]
        price_out: Option<f64>,
    },
    /// Save the API key in the keyring. Read from a hidden prompt, or from standard input when piped; never an argument.
    SetKey,
    /// Remove the saved API key.
    ClearKey,
    /// Accept the privacy notice without being asked on the next run.
    Acknowledge,
}

#[derive(clap::Args)]
struct ModelArgs {
    /// OpenAI-compatible endpoint up to the version segment (Ollama: http://localhost:11434/v1). Default: the saved setting.
    #[arg(long, env = "KILAT_BASE_URL")]
    base_url: Option<String>,
    /// Model name. Default: the saved setting.
    #[arg(long, env = "KILAT_MODEL")]
    model: Option<String>,
    /// The model has no tool calling: ask for the action as JSON text instead.
    #[arg(long)]
    no_tools: bool,
    /// The model answers with coordinates on a 1000x1000 grid over the screen, not in pixels (Qwen-VL does).
    #[arg(long)]
    relative_coords: bool,
    /// Give the model no screenshot: OCR and a detector list the screen's elements, and it acts on them by id.
    #[arg(long)]
    text_only: bool,
    #[command(flatten)]
    limits: Limits,
}

impl ModelArgs {
    fn request(&self, task: &str) -> RunRequest {
        RunRequest {
            task: task.to_owned(),
            base_url: self.base_url.clone().unwrap_or_default(),
            model: self.model.clone().unwrap_or_default(),
            no_tools: self.no_tools,
            relative_coords: self.relative_coords,
            text_only: self.text_only,
            max_cost: None,
            price: None,
            debrief: false,
            limits: self.limits.clone(),
            api_key: None,
        }
    }
}

/// Kilat's folder under the XDG variable, else (Windows) the given profile variable, else `~/<home_sub>`.
fn user_dir(xdg: &str, windows: &str, home_sub: &str) -> PathBuf {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    var(xdg)
        .or_else(|| if cfg!(windows) { var(windows) } else { None })
        .or_else(|| var("HOME").map(|h| h.join(home_sub)))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("kilat")
}

pub(crate) fn state_dir() -> PathBuf {
    user_dir("XDG_STATE_HOME", "LOCALAPPDATA", ".local/state")
}

fn describe(e: &Event) -> String {
    match e {
        Event::Acted { step, proposal } => match &proposal.action {
            Action::Done { summary } => format!("{step:>2}. done: {summary}"),
            Action::Fail { reason } => format!("{step:>2}. gave up: {reason}"),
            Action::Ask { question } => format!("{step:>2}. asks: {question}"),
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
        Event::Steered { step, text } => format!("{step:>2}. you said: {text}"),
        Event::Captured { step, .. } => format!("{step:>2}. captured"),
        Event::Invalid { step, problem, .. } => format!("{step:>2}. invalid reply: {problem}"),
        Event::Decided {
            step,
            prompt_tokens,
            completion_tokens,
            ..
        } => format!("{step:>2}. replied ({prompt_tokens} in / {completion_tokens} out)"),
        Event::Prompted { step, call, .. } => format!("{step:>2}. sent the {call} request"),
        Event::Perceived { step, elements, .. } => {
            format!("{step:>2}. saw {} elements", elements.len())
        }
        Event::Verified { step, verdict } => format!("{step:>2}. safety check: {verdict}"),
        Event::Debrief { step, text } => format!("{step:>2}. debrief: {text}"),
        Event::Halted { step, halt } => match halt {
            Halt::Stopped => format!("{step:>2}. stopped"),
            Halt::StepBudget => format!("{step:>2}. out of steps"),
            Halt::TimeBudget => format!("{step:>2}. out of time"),
            Halt::CostBudget => format!("{step:>2}. spent the cost cap"),
            Halt::Failed(why) => format!("{step:>2}. failed: {why}"),
            Halt::Asked(_) => format!("{step:>2}. waiting for an answer"),
            Halt::Done(_) => format!("{step:>2}. finished"),
        },
    }
}

/// Runs one task and writes its trace and screenshots under `sessions/<id>`. `on_event` sees every event as well.
async fn run_task<C: Computer, F: Confirmer>(
    pc: &mut C,
    req: &RunRequest,
    confirmer: &F,
    session: &daemon::Session,
    mut on_event: impl FnMut(&Event),
) -> Result<kilat_core::Outcome, String> {
    let (id, meter) = (&session.id, &session.live.meter);
    let cfg = req.config();
    let provider = OpenAiProvider::new(cfg.clone())
        .map_err(|e| e.to_string())?
        .with_meter(meter.clone());
    let dir = state_dir().join("sessions").join(id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("trace.jsonl");
    let mut trace = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let header = serde_json::json!({"task": req.task, "model": cfg.model, "base_url": cfg.base_url, "started_ms": id.parse::<u128>().unwrap_or(0), "version": env!("KILAT_VERSION"), "system_prompt": kilat_core::system_prompt(req.text_only)});
    writeln!(trace, "{header}").map_err(|e| e.to_string())?;
    eprintln!("trace: {}", path.display());

    let began = std::time::Instant::now();
    let outcome = kilat_core::run_steered(
        pc,
        &provider,
        confirmer,
        session.stop_signal(),
        &session.live,
        &req.task,
        req.budget(),
        |e| {
            if let Event::Captured { step, jpeg } = e {
                let _ = std::fs::write(dir.join(format!("step-{step}.jpg")), jpeg);
            }
            if let Ok(mut line) = serde_json::to_value(e) {
                line["t"] = serde_json::json!(began.elapsed().as_millis() as u64);
                let _ = writeln!(trace, "{line}");
            }
            on_event(e);
        },
    )
    .await;
    // After the final event, so the usage a client reads for this session matches the trace.
    let usage = serde_json::json!({"kind": "usage", "usage": meter.snapshot()});
    let _ = writeln!(trace, "{usage}");
    Ok(outcome)
}

thread_local! {
    /// When the current step's screenshot was taken, and what the model's reply for it cost.
    static STEP: std::cell::RefCell<(Option<std::time::Instant>, String)> = const { std::cell::RefCell::new((None, String::new())) };
}

/// Terminal observer: one line per step on stderr, ending in the seconds since the screenshot and the tokens the reply cost.
pub(crate) fn print_event(e: &Event) {
    match e {
        Event::Captured { .. } => {
            STEP.with_borrow_mut(|s| *s = (Some(std::time::Instant::now()), String::new()))
        }
        Event::Decided {
            prompt_tokens,
            completion_tokens,
            ..
        } => {
            STEP.with_borrow_mut(|s| s.1 = format!("{prompt_tokens} in / {completion_tokens} out"))
        }
        Event::Acted { .. } => {
            let (began, tokens) = STEP.with_borrow(Clone::clone);
            let took = began.map_or(0.0, |t| t.elapsed().as_secs_f32());
            eprintln!("{}  [{took:.1}s, {tokens}]", describe(e));
        }
        Event::Prompted { .. } | Event::Perceived { .. } => {} // trace only
        _ => eprintln!("{}", describe(e)),
    }
}

async fn run(task: String, args: ModelArgs) -> Result<i32, String> {
    let stop = control::stop_signal()?;
    let halt = client::run_session(&args.request(&task), &stop, client::Approve::Ask)
        .await?
        .halt;
    if let Halt::Done(summary) | Halt::Asked(summary) = &halt {
        println!("{summary}");
    }
    Ok(halt.exit_code())
}

#[allow(clippy::too_many_arguments)]
async fn eval(
    suite: PathBuf,
    target: f64,
    approve_low_risk: bool,
    repeat: u32,
    json: Option<PathBuf>,
    only: Vec<String>,
    debrief: bool,
    args: ModelArgs,
) -> Result<i32, String> {
    let tasks = eval::load(&suite, &only)?;
    let stop = control::stop_signal()?;
    let model = args.model.as_deref().unwrap_or("saved settings");
    let mut runs: Vec<Vec<eval::Result>> = Vec::new();
    for pass in 1..=repeat.max(1) {
        if repeat > 1 {
            eprintln!("=== pass {pass} of {repeat}");
        }
        let mut results = Vec::new();
        for t in &tasks {
            eprintln!("== {}", t.id);
            eval::shell(t.setup.as_deref().unwrap_or("exit 0"), &[])?;
            let began = std::time::Instant::now();
            let approve = match (t.approve, approve_low_risk) {
                (true, _) => client::Approve::All,
                (false, true) => client::Approve::LowRisk,
                (false, false) => client::Approve::Ask,
            };
            let mut req = args.request(&t.task);
            req.debrief = debrief;
            let done = client::run_session(&req, &stop, approve).await?;
            if done.halt == Halt::Stopped {
                eprintln!("stopped: the remaining tasks were not run");
                return Ok(done.halt.exit_code());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            let (passed, note) = eval::shell(&t.check, &eval::outcome(&done))?;
            results.push(eval::Result {
                id: t.id.clone(),
                passed,
                note,
                seconds: began.elapsed().as_secs(),
                halt: done.halt,
                steps: done.steps,
                usage: done.usage,
                holds: done.holds,
                debrief: done.debrief,
            });
        }
        print!("{}", eval::table(model, &results));
        runs.push(results);
    }
    if runs.len() > 1 {
        print!("{}", eval::summary(&runs));
    }
    if let Some(path) = json {
        let text =
            serde_json::to_string_pretty(&eval::json(model, &runs)).map_err(|e| e.to_string())?;
        std::fs::write(&path, text)
            .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    }
    let all: Vec<&eval::Result> = runs.iter().flatten().collect();
    let passed = all.iter().filter(|r| r.passed).count();
    Ok(i32::from(
        (passed as f64 / all.len().max(1) as f64) < target,
    ))
}

/// Opens the computer for each session and closes it after, so the screen-share indicator is off between runs.
#[cfg(any(target_os = "linux", target_os = "windows"))]
struct Real;

#[cfg(any(target_os = "linux", target_os = "windows"))]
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
                Ok(pc) => fence::Fenced {
                    inner: pc,
                    fence: &s.fence,
                },
                Err(e) => return fail(e),
            };
            let ask = daemon::Ask(s.clone());
            if let Err(e) = run_task(&mut pc, &req, &ask, &s, |e| s.record(e)).await {
                fail(e);
            }
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
async fn serve() -> Result<(), String> {
    let env = daemon::Env {
        keys: Box::new(settings::Keyring),
        settings_path: settings::path(),
        quit: Default::default(),
    };
    daemon::serve(&daemon::socket_path(), Real, env).await
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn unsupported() -> String {
    kilat_core::backends::choose(std::env::consts::OS, None).unwrap_err()
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
async fn serve() -> Result<(), String> {
    Err(unsupported())
}

pub(crate) fn config_dir() -> PathBuf {
    user_dir("XDG_CONFIG_HOME", "APPDATA", ".config")
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
async fn open_computer() -> Result<kilat_core::backends::Screen, String> {
    use kilat_core::backends::{Kind, Screen};

    let kind = kilat_core::backends::choose(
        std::env::consts::OS,
        kilat_core::backends::current_session().as_deref(),
    )?;
    match kind {
        Kind::CuaDriver => kilat_core::backends::cua::CuaDriver::spawn()
            .await
            .map(|c| Screen::Cua(Box::new(c)))
            .map_err(|e| e.to_string()),
        #[cfg(all(target_os = "linux", feature = "wayland"))]
        Kind::GnomeWayland => open_wayland().await.map(Screen::Wayland),
        #[cfg(target_os = "linux")]
        Kind::X11 => kilat_core::backends::x11::X11::open()
            .map(|c| Screen::X11(Box::new(c)))
            .map_err(|e| e.to_string()),
        #[allow(unreachable_patterns)]
        // a build without Wayland, or a non-Linux OS, cannot open these
        _ => Err(format!("this build cannot open the {kind:?} backend")),
    }
}

#[cfg(all(target_os = "linux", feature = "wayland"))]
async fn open_wayland() -> Result<kilat_core::backends::gnome_wayland::GnomeWayland, String> {
    use kilat_core::backends::gnome_wayland::GnomeWayland;
    use std::os::unix::fs::PermissionsExt;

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

#[cfg(any(target_os = "linux", target_os = "windows"))]
async fn probe(
    out: PathBuf,
    act: Option<Vec<String>>,
    drag: Option<Vec<u32>>,
) -> Result<(), String> {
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
    if let Some(d) = drag {
        let scale = Scale {
            frame_w: frame.width,
            frame_h: frame.height,
            screen_w: frame.screen_width,
            screen_h: frame.screen_height,
        };
        let point = |x, y| {
            scale
                .to_screen(x, y)
                .ok_or("drag point is outside the frame")
        };
        let (from, to) = (point(d[0], d[1])?, point(d[2], d[3])?);
        pc.perform(&InputAction::Drag { from, to })
            .await
            .map_err(|e| e.to_string())?;
        eprintln!("dragged {from:?} to {to:?}");
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
async fn probe(_: PathBuf, _: Option<Vec<String>>, _: Option<Vec<u32>>) -> Result<(), String> {
    Err(unsupported())
}

async fn settings_cmd(action: Option<SettingsCmd>) -> Result<(), String> {
    match action {
        None => client::settings_show().await.map(|t| println!("{t}")),
        Some(SettingsCmd::Set {
            base_url,
            model,
            no_tools,
        }) => {
            client::settings_set(
                serde_json::json!({ "base_url": base_url, "model": model, "no_tools": no_tools }),
            )
            .await
        }
        Some(SettingsCmd::Profile {
            model,
            relative_coords,
            no_tools,
            price_in,
            price_out,
        }) => {
            client::settings_set(serde_json::json!({ "profile": {
                "model": model, "relative_coords": relative_coords, "no_tools": no_tools,
                "price_in": price_in, "price_out": price_out } }))
            .await
        }
        Some(SettingsCmd::SetKey) => {
            let key = read_secret()?;
            client::settings_set(serde_json::json!({ "api_key": key })).await?;
            eprintln!("API key saved in the keyring");
            Ok(())
        }
        Some(SettingsCmd::ClearKey) => {
            client::settings_set(serde_json::json!({ "api_key": "" })).await
        }
        Some(SettingsCmd::Acknowledge) => client::settings_acknowledge().await,
    }
}

/// The key comes from a hidden prompt on a terminal, or one line of standard input when piped.
fn read_secret() -> Result<String, String> {
    use std::io::IsTerminal;
    let key = if std::io::stdin().is_terminal() {
        rpassword::prompt_password("API key (hidden): ").map_err(|e| e.to_string())?
    } else {
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        line
    };
    let key = key.trim().to_owned();
    if key.is_empty() {
        return Err("no key given".into());
    }
    Ok(key)
}

fn main() -> ExitCode {
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let code = rt.block_on(real_main());
    // A confirmation prompt still waiting on stdin must not keep the process alive after the run ended.
    rt.shutdown_background();
    code
}

async fn real_main() -> ExitCode {
    match Cli::parse().command {
        Command::Probe { out, act, drag } => match probe(out, act, drag).await {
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
        Command::Perceive {
            image,
            ocr,
            detect,
            out,
            threads,
            rows,
            json,
        } => {
            let run = move || perceive(&image, ocr, detect, threads, json, rows, &out);
            finish(
                "perceive",
                tokio::task::spawn_blocking(run)
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r),
            )
        }
        Command::Dash { root, port } => finish("dash", dash::serve(root, port).await.map(|()| 0)),
        Command::Daemon => finish("daemon", serve().await.map(|()| 0)),
        Command::Settings { action } => finish("settings", settings_cmd(action).await.map(|()| 0)),
        Command::Stop => finish(
            "stop",
            client::stop()
                .await
                .map(|id| eprintln!("stop sent to session {id}"))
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
            approve_low_risk,
            repeat,
            json,
            only,
            debrief,
            model,
        } => finish(
            "eval",
            eval(
                suite,
                target,
                approve_low_risk,
                repeat,
                json,
                only,
                debrief,
                model,
            )
            .await,
        ),
    }
}

/// `kilat perceive`: blocking (model download, ONNX), so it runs off the async threads.
fn perceive(
    image: &Path,
    ocr: bool,
    detect: bool,
    threads: usize,
    json: bool,
    rows: usize,
    out: &Path,
) -> Result<i32, String> {
    let png = std::fs::read(image).map_err(|e| format!("{}: {e}", image.display()))?;
    let img = kilat_ocr::decode_image(&png).map_err(|e| e.to_string())?;
    let merged = !ocr && !detect;
    let started = std::time::Instant::now();
    let err = |e: kilat_ocr::OcrError| e.to_string();
    let texts = (ocr || merged)
        .then(|| kilat_ocr::Ocr::load(threads))
        .transpose()
        .map_err(err)?;
    let icons = (detect || merged)
        .then(|| kilat_ocr::Detector::load(threads))
        .transpose()
        .map_err(err)?;
    let loaded = started.elapsed();
    let lines = texts
        .map(|o| o.read(&img))
        .transpose()
        .map_err(err)?
        .unwrap_or_default();
    let found = icons
        .map(|d| d.detect(&img))
        .transpose()
        .map_err(err)?
        .unwrap_or_default();
    eprintln!(
        "load_ms={} read_ms={} lines={} boxes={}",
        loaded.as_millis(),
        (started.elapsed() - loaded).as_millis(),
        lines.len(),
        found.len()
    );
    if merged {
        let (w, h) = (img.width(), img.height());
        let mut elements = kilat_ocr::compose(&lines, &found, w, h);
        for (i, e) in elements.iter_mut().enumerate() {
            e.id = i as u32 + 1;
        }
        let text = kilat_core::perceive::render_map(&elements, w, h, rows, None);
        println!("{text}");
        eprintln!("~{} tokens", text.len() / 4);
        let marks: Vec<_> = elements.iter().map(|e| (e.bounds, Some(e.id))).collect();
        kilat_ocr::annotate(&img, &marks)
            .save(out)
            .map_err(|e| format!("{}: {e}", out.display()))?;
        eprintln!("marked {}", out.display());
        return Ok(0);
    }
    for b in &lines {
        if json {
            println!(
                "{}",
                serde_json::json!({"text": b.text, "score": b.score, "bounds": b.bounds})
            );
        } else {
            println!(
                "{:>5} {:>5} {:>4} {:>4}  {}",
                b.bounds[0], b.bounds[1], b.bounds[2], b.bounds[3], b.text
            );
        }
    }
    for d in &found {
        if json {
            println!("{}", serde_json::json!({"box": d.bounds, "score": d.score}));
        } else {
            println!(
                "{:>5} {:>5} {:>4} {:>4}  <icon {:.2}>",
                d.bounds[0], d.bounds[1], d.bounds[2], d.bounds[3], d.score
            );
        }
    }
    if detect {
        let boxes: Vec<_> = found.iter().map(|d| (d.bounds, None)).collect();
        kilat_ocr::annotate(&img, &boxes)
            .save(out)
            .map_err(|e| format!("{}: {e}", out.display()))?;
        eprintln!("annotated {}", out.display());
    }
    Ok(0)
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
    use kilat_core::Proposal;

    #[test]
    fn step_lines_name_the_outcome() {
        let click = Proposal {
            id: None,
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
