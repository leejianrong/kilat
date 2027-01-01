// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! `kilat report`: one self-contained HTML page from a session's trace and screenshots.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::Value;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Builds the page. Model text and screen content are untrusted, so every string is escaped.
/// `jpeg(step)` returns that step's screenshot if it was saved.
pub fn render(trace: &str, jpeg: impl Fn(u64) -> Option<Vec<u8>>) -> String {
    let lines: Vec<Value> = trace
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let header = lines.iter().find(|l| l.get("task").is_some());
    let mut body = String::new();
    for ev in &lines {
        let step = ev.get("step").and_then(Value::as_u64).unwrap_or(0);
        match text(ev, "kind") {
            "captured" => {
                let _ = write!(body, "<section><h2>Step {step}</h2>");
                if let Some(bytes) = jpeg(step) {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                    let _ = write!(
                        body,
                        "<img alt=\"Screenshot at step {step}\" src=\"data:image/jpeg;base64,{b64}\">"
                    );
                }
            }
            "decided" => {
                let _ = write!(
                    body,
                    "<p class=\"meta\">{} in / {} out tokens{}</p>",
                    ev["prompt_tokens"],
                    ev["completion_tokens"],
                    ev["t"].as_u64().map_or(String::new(), |t| format!(
                        " · at {:.1}s",
                        t as f64 / 1000.0
                    )),
                );
                if let Some(r) = ev["reasoning"].as_str() {
                    let _ = write!(
                        body,
                        "<details><summary>what it said</summary><pre>{}</pre></details>",
                        esc(r)
                    );
                }
            }
            "debrief" => {
                let _ = write!(
                    body,
                    "<section><h2>Debrief</h2><pre>{}</pre></section>",
                    esc(text(ev, "text"))
                );
            }
            "verified" => {
                let _ = write!(
                    body,
                    "<p class=\"meta\">safety check: {}</p>",
                    esc(text(ev, "verdict"))
                );
            }
            "acted" => {
                let p = &ev["proposal"];
                let mut action = p.clone();
                if let Some(o) = action.as_object_mut() {
                    o.remove("intent");
                    o.remove("risk");
                }
                let _ = write!(
                    body,
                    "<p><b>{}</b> <span class=\"risk {r}\">risk: {r}</span></p><p><code>{}</code></p></section>",
                    esc(text(p, "intent")),
                    esc(&action.to_string()),
                    r = esc(text(p, "risk")),
                );
            }
            "confirming" => {
                let _ = write!(
                    body,
                    "<p class=\"note\">Held for a person: {} ({}).</p>",
                    esc(text(ev, "intent")),
                    esc(text(ev, "reason"))
                );
            }
            "answered" => {
                let allowed = ev.get("allowed").and_then(Value::as_bool) == Some(true);
                let _ = write!(
                    body,
                    "<p class=\"note\">Person {}.</p>",
                    if allowed { "allowed it" } else { "denied it" }
                );
            }
            "invalid" => {
                let _ = write!(
                    body,
                    "<p class=\"note\">Unusable reply: {}</p>",
                    esc(text(ev, "problem"))
                );
            }
            "halted" => {
                let h = &ev["halt"];
                let _ = write!(
                    body,
                    "<p class=\"end\">Ended: {} {}</p>",
                    esc(text(h, "halt")),
                    esc(text(h, "detail"))
                );
            }
            "usage" => {
                let u = serde_json::from_value(ev["usage"].clone()).unwrap_or_default();
                let _ = write!(
                    body,
                    "<p class=\"note\">Tokens: {}.</p>",
                    esc(&crate::eval::tokens(&u))
                );
            }
            _ => {}
        }
    }
    let task = header.map_or("", |h| text(h, "task"));
    let meta = header.map_or(String::new(), |h| {
        format!("{} at {}", text(h, "model"), text(h, "base_url"))
    });
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Kilat run: {t}</title>\
<style>body{{font:15px/1.5 system-ui,sans-serif;max-width:960px;margin:0 auto;padding:16px;background:#14161a;color:#e8eaed}}\
img{{width:100%;border:1px solid #2d323b;border-radius:6px}}section{{border-top:1px solid #2d323b;margin-top:16px}}\
code{{background:#0d0f12;padding:2px 6px;border-radius:4px}}.risk,.meta{{color:#98a0ab;font-size:13px}}pre{{white-space:pre-wrap}}.risk.low{{color:#e6b450}}\
.risk.none{{color:#5fc28a}}.note{{color:#e6b450}}.end{{font-weight:600}}</style></head><body>\
<h1>{t}</h1><p>{m}</p>{body}</body></html>",
        t = esc(task),
        m = esc(&meta),
    )
}

/// The session to report on: a directory, a session id under `sessions`, or the newest one.
pub fn find_session(state: &Path, arg: Option<&str>) -> Result<PathBuf, String> {
    let sessions = state.join("sessions");
    let dir = match arg {
        Some(a) if Path::new(a).is_dir() => PathBuf::from(a),
        Some(a) => sessions.join(a),
        None => std::fs::read_dir(&sessions)
            .map_err(|e| format!("no sessions in {}: {e}", sessions.display()))?
            .filter_map(Result::ok)
            .filter_map(|e| Some((e.file_name().to_str()?.parse::<u64>().ok()?, e.path())))
            .max()
            .map(|(_, p)| p)
            .ok_or_else(|| format!("no sessions in {}", sessions.display()))?,
    };
    dir.join("trace.jsonl")
        .is_file()
        .then_some(dir.clone())
        .ok_or_else(|| format!("no trace.jsonl in {}", dir.display()))
}

/// Writes the report next to the trace (or to `out`) and returns its path.
pub fn write(dir: &Path, out: Option<PathBuf>) -> Result<PathBuf, String> {
    let trace = std::fs::read_to_string(dir.join("trace.jsonl")).map_err(|e| e.to_string())?;
    let html = render(&trace, |n| {
        std::fs::read(dir.join(format!("step-{n}.jpg"))).ok()
    });
    let out = out.unwrap_or_else(|| dir.join("report.html"));
    std::fs::write(&out, html).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = r#"{"base_url":"http://m/v1","model":"semula","started_ms":1,"task":"add <b>two</b>"}
{"kind":"captured","step":1}
{"kind":"acted","step":1,"proposal":{"intent":"click <script>x</script>","risk":"none","action":"click","x":1,"y":2,"button":"left","double":false}}
{"kind":"captured","step":2}
{"kind":"confirming","step":2,"intent":"delete it","risk":"destructive","reason":"destructive"}
{"kind":"answered","step":2,"allowed":false}
{"kind":"halted","step":2,"halt":{"halt":"done","detail":"ok & done"}}
{"kind":"usage","usage":{"requests":3,"prompt_tokens":12300,"completion_tokens":400,"unreported":0}}
"#;

    #[test]
    fn shows_task_steps_and_outcome_and_escapes_model_text() {
        let html = render(TRACE, |_| None);
        assert!(html.contains("add &lt;b&gt;two&lt;/b&gt;"), "task escaped");
        assert!(html.contains("click &lt;script&gt;"), "intent escaped");
        assert!(!html.contains("<script>"), "no raw script from the trace");
        assert!(html.contains("Step 1") && html.contains("Step 2"));
        assert!(html.contains("Person denied it"));
        assert!(html.contains("Ended: done ok &amp; done"));
        assert!(html.contains("Tokens: 12.3k in / 0.4k out"));
        assert!(html.contains("&quot;action&quot;:&quot;click&quot;"));
    }

    #[test]
    fn shows_tokens_time_reasoning_and_the_safety_verdict() {
        let trace = concat!(
            "{\"task\":\"t\",\"model\":\"m\"}\n",
            "{\"kind\":\"captured\",\"step\":1,\"t\":10}\n",
            "{\"kind\":\"decided\",\"step\":1,\"prompt_tokens\":3500,\"completion_tokens\":90,\"raw\":\"{}\",\"reasoning\":\"<b>hmm</b>\",\"t\":2500}\n",
            "{\"kind\":\"verified\",\"step\":1,\"verdict\":\"allow\",\"t\":3100}\n",
        );
        let html = render(trace, |_| None);
        assert!(html.contains("3500 in / 90 out tokens · at 2.5s"), "{html}");
        assert!(
            html.contains("&lt;b&gt;hmm&lt;/b&gt;"),
            "reasoning is escaped"
        );
        assert!(html.contains("safety check: allow"));
    }

    #[test]
    fn embeds_only_screenshots_that_exist() {
        let html = render(TRACE, |n| (n == 1).then(|| b"jpg".to_vec()));
        assert_eq!(html.matches("data:image/jpeg;base64,").count(), 1);
    }

    #[test]
    fn newest_session_is_the_highest_number() {
        let state = std::env::temp_dir().join(format!("kilat-report-{}", std::process::id()));
        for id in ["9", "10"] {
            let d = state.join("sessions").join(id);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("trace.jsonl"), TRACE).unwrap();
        }
        let dir = find_session(&state, None).unwrap();
        assert!(dir.ends_with("10"), "{dir:?}");
        let out = write(&dir, None).unwrap();
        assert!(std::fs::read_to_string(out).unwrap().contains("Step 1"));
        assert!(find_session(&state, Some("nope")).is_err());
        std::fs::remove_dir_all(state).unwrap();
    }
}
