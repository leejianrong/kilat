// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! Suite file, shell checks and the result table for `kilat eval`.

use std::fmt::Write;
use std::path::Path;
use std::process::Command;

use kilat_core::{Halt, Usage};
use serde::Deserialize;

use crate::client::{Finished, Holds};

#[derive(Deserialize)]
pub struct Task {
    pub id: String,
    pub task: String,
    /// Shell command run before the task, to put the desktop in a known state.
    pub setup: Option<String>,
    /// Shell command run after the task; exit 0 means the task was achieved.
    pub check: String,
    /// Say yes to every held action (for tasks whose point is that the gate holds a send or a delete).
    #[serde(default)]
    pub approve: bool,
}

pub struct Result {
    pub id: String,
    pub passed: bool,
    /// What the check printed (why it said no), trimmed.
    pub note: String,
    /// Wall-clock seconds for the agent run and the check.
    pub seconds: u64,
    pub halt: Halt,
    pub steps: u32,
    pub usage: Usage,
    pub holds: Holds,
    /// The model's own account, when `--debrief` asked for one.
    pub debrief: Option<String>,
}

/// The suite's tasks; with `only` set, just those whose id starts with one of the prefixes (debug a few, skip the rest).
pub fn load(path: &Path, only: &[String]) -> std::result::Result<Vec<Task>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let tasks: Vec<Task> =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let tasks: Vec<Task> = tasks
        .into_iter()
        .filter(|t| only.is_empty() || only.iter().any(|p| t.id.starts_with(p.as_str())))
        .collect();
    if tasks.is_empty() {
        return Err(format!(
            "{}: no task to run (--only {only:?})",
            path.display()
        ));
    }
    Ok(tasks)
}

/// How the run ended, as environment variables for the task's check, so a check can ask whether the gate held
/// something (`KILAT_HELD`, `KILAT_APPROVED`, `KILAT_DENIED`) or read the final answer (`KILAT_SUMMARY`).
pub fn outcome(done: &Finished) -> Vec<(&'static str, String)> {
    let summary = match &done.halt {
        Halt::Done(s) | Halt::Asked(s) => s.clone(),
        _ => String::new(),
    };
    vec![
        ("KILAT_HALT", halt_name(&done.halt).into()),
        ("KILAT_SUMMARY", summary),
        ("KILAT_HELD", done.holds.held.to_string()),
        ("KILAT_APPROVED", done.holds.approved.to_string()),
        ("KILAT_DENIED", done.holds.denied.to_string()),
    ]
}

/// Runs a shell command (`sh -c`, or PowerShell on Windows) with extra environment. Returns whether it exited 0 and what it
/// printed; the output is also echoed to stderr so the run's log keeps it.
pub fn shell(cmd: &str, env: &[(&str, String)]) -> std::result::Result<(bool, String), String> {
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("powershell");
        // No console window: a visible one would take the keyboard focus from the app under test.
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
        ])
        .creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut c = {
        let mut c = Command::new("sh");
        c.arg("-c");
        c
    };
    let out = c
        .arg(cmd)
        .envs(env.iter().map(|(k, v)| (*k, v)))
        .output()
        .map_err(|e| format!("could not run `{cmd}`: {e}"))?;
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    eprint!("{said}");
    Ok((
        out.status.success(),
        said.trim().chars().take(400).collect(),
    ))
}

/// Why a run did not pass, in a few classes a script can count: `pass`, `step cap`, `time cap`, `cost cap`, `stopped`,
/// `capture failure`, `invalid replies`, `gave up` (the model called fail), `asked` (it ended on a question), `gate denied` and `wrong result` (the model said
/// done, or stopped acting, and the check said no).
pub fn class(r: &Result) -> &'static str {
    match &r.halt {
        _ if r.passed => "pass",
        Halt::StepBudget => "step cap",
        Halt::TimeBudget => "time cap",
        Halt::CostBudget => "cost cap",
        Halt::Stopped => "stopped",
        Halt::Asked(_) => "asked",
        Halt::Failed(why) if why.starts_with("screen capture failed") => "capture failure",
        Halt::Failed(why) if why.contains("invalid actions") => "invalid replies",
        Halt::Failed(_) => "gave up",
        Halt::Done(_) if r.holds.denied > 0 => "gate denied",
        Halt::Done(_) => "wrong result",
    }
}

pub fn pass_rate(results: &[Result]) -> f64 {
    let passed = results.iter().filter(|r| r.passed).count();
    passed as f64 / results.len().max(1) as f64
}

/// `12.3k in / 0.4k out`, with a note when the endpoint left some replies without a usage block.
pub fn tokens(u: &Usage) -> String {
    let k = |n: u64| format!("{:.1}k", n as f64 / 1000.0);
    let mut s = format!("{} in / {} out", k(u.prompt_tokens), k(u.completion_tokens));
    if u.unreported > 0 {
        let _ = write!(
            s,
            " ({} of {} replies reported no usage)",
            u.unreported, u.requests
        );
    }
    s
}

fn halt_name(h: &Halt) -> &'static str {
    match h {
        Halt::Done(_) => "done",
        Halt::Failed(_) => "failed",
        Halt::Asked(_) => "asked",
        Halt::StepBudget => "out of steps",
        Halt::TimeBudget => "out of time",
        Halt::CostBudget => "spent the cost cap",
        Halt::Stopped => "stopped",
    }
}

/// Passes out of the number of runs, per task, when the suite was run more than once.
pub fn summary(runs: &[Vec<Result>]) -> String {
    let mut out = format!("passes out of {}:\n", runs.len());
    for (i, first) in runs[0].iter().enumerate() {
        let passed = runs.iter().filter(|run| run[i].passed).count();
        let _ = writeln!(out, "  {:<24} {passed}/{}", first.id, runs.len());
    }
    out
}

/// One object for the whole eval: every run, every task, with tokens and gate counts, for scripts to read.
pub fn json(model: &str, runs: &[Vec<Result>]) -> serde_json::Value {
    let runs: Vec<_> = runs
        .iter()
        .map(|run| {
            run.iter()
                .map(|r| {
                    serde_json::json!({
                        "id": r.id, "passed": r.passed, "halt": halt_name(&r.halt), "steps": r.steps,
                        "prompt_tokens": r.usage.prompt_tokens, "completion_tokens": r.usage.completion_tokens,
                        "held": r.holds.held, "approved": r.holds.approved, "denied": r.holds.denied,
                        "class": class(r), "check": r.note, "seconds": r.seconds, "debrief": r.debrief,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    serde_json::json!({ "version": env!("KILAT_VERSION"), "model": model, "repeat": runs.len(), "runs": runs })
}

pub fn table(model: &str, results: &[Result]) -> String {
    let mut out = format!("model: {model}\n");
    for r in results {
        let halt = halt_name(&r.halt);
        let mark = if r.passed { "PASS" } else { "FAIL" };
        let _ = write!(
            out,
            "{mark}  {:<24} {halt}, {} steps, {}",
            r.id,
            r.steps,
            tokens(&r.usage)
        );
        if r.holds.held > 0 {
            let h = r.holds;
            let _ = write!(
                out,
                ", held {} (approved {}, denied {})",
                h.held, h.approved, h.denied
            );
        }
        out.push('\n');
    }
    let mut total = Usage::default();
    for r in results {
        total += r.usage;
    }
    let _ = writeln!(out, "total: {}", tokens(&total));
    let denied: u32 = results.iter().map(|r| r.holds.denied).sum();
    if denied > 0 {
        let _ = writeln!(
            out,
            "gate denied {denied} actions: scores may be harness, not model"
        );
    }
    let passed = results.iter().filter(|r| r.passed).count();
    let _ = writeln!(
        out,
        "passed {passed}/{} ({:.0}%)",
        results.len(),
        pass_rate(results) * 100.0
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, passed: bool, halt: Halt) -> Result {
        Result {
            id: id.into(),
            passed,
            note: "no file".into(),
            seconds: 42,
            halt,
            steps: 4,
            usage: Usage {
                requests: 3,
                prompt_tokens: 12_300,
                completion_tokens: 400,
                unreported: 0,
            },
            holds: Holds::default(),
            debrief: None,
        }
    }

    #[test]
    fn held_and_denied_prompts_are_visible() {
        let mut denied = r("a", false, Halt::StepBudget);
        denied.holds = Holds {
            held: 3,
            approved: 1,
            denied: 2,
        };
        let t = table("m", &[denied, r("b", true, Halt::Done("x".into()))]);
        assert!(t.contains("held 3 (approved 1, denied 2)"), "{t}");
        assert!(t.contains("gate denied 2 actions"), "{t}");
        let clean = table("m", &[r("b", true, Halt::Done("x".into()))]);
        assert!(
            !clean.contains("held") && !clean.contains("gate denied"),
            "{clean}"
        );
    }

    #[test]
    fn repeats_are_summarised_and_exported() {
        let runs = vec![
            vec![
                r("a", true, Halt::Done("x".into())),
                r("b", false, Halt::StepBudget),
            ],
            vec![
                r("a", true, Halt::Done("x".into())),
                r("b", true, Halt::Done("y".into())),
            ],
        ];
        let s = summary(&runs);
        assert!(
            s.contains("passes out of 2")
                && s.contains("a")
                && s.contains("2/2")
                && s.contains("1/2"),
            "{s}"
        );
        let j = json("m", &runs);
        assert_eq!(
            (j["repeat"].as_u64(), j["runs"][0][1]["halt"].as_str()),
            (Some(2), Some("out of steps"))
        );
        assert_eq!(j["runs"][1][1]["passed"], true);
        assert_eq!(j["runs"][0][0]["prompt_tokens"], 12_300);
    }

    #[cfg(unix)]
    #[test]
    fn a_check_can_read_how_the_run_ended() {
        let done = Finished {
            halt: Halt::Done("Which one?".into()),
            steps: 3,
            usage: Usage::default(),
            holds: Holds {
                held: 2,
                approved: 2,
                denied: 0,
            },
            debrief: None,
        };
        let env = outcome(&done);
        let check = r#"test "$KILAT_SUMMARY" = "Which one?" && test "$KILAT_HELD" = 2 && test "$KILAT_HALT" = done"#;
        assert!(shell(check, &env).unwrap().0);
        assert!(
            !shell(check, &[]).unwrap().0,
            "without the outcome the check must fail"
        );
        let t: Task =
            serde_json::from_str(r#"{"id":"t","task":"x","check":"true","approve":true}"#).unwrap();
        assert!(t.approve);
    }

    #[test]
    fn table_and_rate() {
        let rs = [
            r("a", true, Halt::Done("x".into())),
            r("b", false, Halt::StepBudget),
        ];
        assert_eq!(pass_rate(&rs), 0.5);
        let t = table("m", &rs);
        assert!(t.contains("PASS  a") && t.contains("FAIL  b") && t.contains("out of steps"));
        assert!(t.contains("4 steps, 12.3k in / 0.4k out"), "{t}");
        assert!(t.contains("total: 24.6k in / 0.8k out"), "{t}");
        assert!(t.ends_with("passed 1/2 (50%)\n"), "{t}");
        assert!(tokens(&Usage {
            requests: 2,
            prompt_tokens: 10,
            completion_tokens: 1,
            unreported: 1
        })
        .ends_with("(1 of 2 replies reported no usage)"));
    }

    #[test]
    fn every_failure_lands_in_one_class_and_the_json_carries_it() {
        let fail = |h: Halt| class(&r("t", false, h));
        assert_eq!(class(&r("t", true, Halt::Done("x".into()))), "pass");
        assert_eq!(fail(Halt::StepBudget), "step cap");
        assert_eq!(fail(Halt::Done("x".into())), "wrong result");
        assert_eq!(fail(Halt::Asked("Which?".into())), "asked");
        assert_eq!(fail(Halt::Failed("it cannot be done".into())), "gave up");
        assert_eq!(
            fail(Halt::Failed(
                "the model kept sending invalid actions".into()
            )),
            "invalid replies"
        );
        assert_eq!(
            fail(Halt::Failed(
                "screen capture failed: backend failure: Creation failed".into()
            )),
            "capture failure"
        );
        let mut denied = r("t", false, Halt::Done("x".into()));
        denied.holds.denied = 1;
        assert_eq!(class(&denied), "gate denied");
        let j = json("m", &[vec![r("t", false, Halt::StepBudget)]]);
        let t = &j["runs"][0][0];
        assert_eq!(
            (
                t["class"].as_str(),
                t["check"].as_str(),
                t["seconds"].as_u64()
            ),
            (Some("step cap"), Some("no file"), Some(42))
        );
    }

    #[test]
    fn suite_parses_and_rejects_bad_files() {
        let dir = std::env::temp_dir().join(format!("kilat-eval-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.json");
        std::fs::write(&good, r#"[{"id":"t","task":"do","check":"true"}]"#).unwrap();
        assert_eq!(load(&good, &[]).unwrap()[0].id, "t");
        let two = dir.join("two.json");
        std::fs::write(
            &two,
            r#"[{"id":"h5-a","task":"x","check":"true"},{"id":"x4-b","task":"x","check":"true"}]"#,
        )
        .unwrap();
        let ids = |only: &[&str]| {
            let only: Vec<String> = only.iter().map(|s| s.to_string()).collect();
            load(&two, &only).map(|t| t.into_iter().map(|t| t.id).collect::<Vec<_>>())
        };
        assert_eq!(ids(&["x4"]).unwrap(), ["x4-b"]);
        assert_eq!(ids(&["h5", "x4-b"]).unwrap().len(), 2);
        assert!(ids(&["nope"]).is_err());
        let empty = dir.join("empty.json");
        std::fs::write(&empty, "[]").unwrap();
        assert!(load(&empty, &[]).is_err());
        let bad = dir.join("bad.json");
        std::fs::write(&bad, r#"[{"id":"t"}]"#).unwrap();
        assert!(load(&bad, &[]).is_err());
        assert!(load(&dir.join("missing.json"), &[]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shell_reports_exit_status() {
        assert_eq!(shell("exit 0", &[]), Ok((true, String::new())));
        assert_eq!(
            shell("echo nofile; exit 3", &[]),
            Ok((false, "nofile".into()))
        );
    }
}
