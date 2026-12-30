// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! A `Computer` driven through `cua-driver mcp` (MIT, a separate process; QUESTIONS Q31). Messages are JSON-RPC, one per
//! line on the child's stdin and stdout. The driver must run in the logged-in desktop session, so Kilat must too.

use std::process::Stdio;
use std::time::Duration;

use base64::Engine;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::computer::{Computer, ComputerError, Frame, InputAction, MouseButton};

const SESSION: &str = "kilat";
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const JPEG_QUALITY: u32 = 80;

/// The driver spawned as a child process.
pub type CuaProcess = CuaDriver<ChildStdout, ChildStdin>;

pub struct CuaDriver<R, W> {
    rx: BufReader<R>,
    tx: W,
    id: u64,
    _child: Option<Child>,
}

fn backend(e: impl std::fmt::Display) -> ComputerError {
    ComputerError::Backend(e.to_string())
}

impl CuaProcess {
    /// Starts `cua-driver mcp` (`$KILAT_CUA_DRIVER`, else `cua-driver` on PATH) with its telemetry off.
    pub async fn spawn() -> Result<Self, ComputerError> {
        let exe = std::env::var("KILAT_CUA_DRIVER").unwrap_or_else(|_| "cua-driver".into());
        let mut child = Command::new(&exe);
        child
            .arg("mcp")
            .env("CUA_TELEMETRY", "0")
            .env("DO_NOT_TRACK", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        // The daemon that hosts this has no console; without the flag Windows gives the driver a visible one.
        #[cfg(windows)]
        child.creation_flags(0x0800_0000);
        let mut child = child
            .spawn()
            .map_err(|e| {
                ComputerError::Unsupported(format!(
                    "cannot start `{exe} mcp` ({e}); install cua-driver or set KILAT_CUA_DRIVER to its path"
                ))
            })?;
        let (tx, rx) = (child.stdin.take(), child.stdout.take());
        let (Some(tx), Some(rx)) = (tx, rx) else {
            return Err(backend("cua-driver gave no stdio"));
        };
        let mut driver = CuaDriver::over(rx, tx);
        driver._child = Some(child);
        driver.handshake().await?;
        Ok(driver)
    }
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> CuaDriver<R, W> {
    /// Speaks MCP over any byte stream pair (tests use in-memory pipes). Call `handshake` before the first tool call.
    pub fn over(rx: R, tx: W) -> Self {
        CuaDriver {
            rx: BufReader::new(rx),
            tx,
            id: 0,
            _child: None,
        }
    }

    pub async fn handshake(&mut self) -> Result<(), ComputerError> {
        self.request(
            "initialize",
            json!({"protocolVersion": "2024-11-05", "capabilities": {},
                   "clientInfo": {"name": "kilat", "version": env!("CARGO_PKG_VERSION")}}),
        )
        .await?;
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await
    }

    async fn send(&mut self, msg: &Value) -> Result<(), ComputerError> {
        let mut line = msg.to_string();
        line.push('\n');
        self.tx.write_all(line.as_bytes()).await.map_err(backend)?;
        self.tx.flush().await.map_err(backend)
    }

    /// Sends a request and waits for the response with the same id, skipping notifications and anything else.
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, ComputerError> {
        self.id += 1;
        let id = self.id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?;
        let wait = async {
            loop {
                let mut line = String::new();
                if self.rx.read_line(&mut line).await.map_err(backend)? == 0 {
                    return Err(backend("cua-driver closed its output"));
                }
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if msg["id"] != id {
                    continue;
                }
                if let Some(e) = msg.get("error") {
                    return Err(backend(format!("cua-driver: {}", e["message"])));
                }
                return Ok(msg["result"].clone());
            }
        };
        tokio::time::timeout(CALL_TIMEOUT, wait)
            .await
            .map_err(|_| backend(format!("cua-driver did not answer {method} in time")))?
    }

    /// Calls one tool in the shared session. A refusal or tool error comes back as `Backend` with the driver's words.
    async fn call(&mut self, tool: &str, mut args: Value) -> Result<Value, ComputerError> {
        args["session"] = json!(SESSION);
        let result = self
            .request("tools/call", json!({"name": tool, "arguments": args}))
            .await?;
        let text = || {
            result["content"]
                .as_array()
                .and_then(|c| c.iter().find_map(|i| i["text"].as_str()))
                .unwrap_or("no details")
                .to_owned()
        };
        if result["isError"] == true {
            return Err(backend(format!("{tool}: {}", text())));
        }
        if let Some(r) = result["structuredContent"].get("refusal") {
            return Err(backend(format!("{tool} refused: {}", r["message"])));
        }
        Ok(result)
    }
}

/// The most wheel notches one scroll action sends.
const MAX_SCROLL_STEPS: u32 = 30;

/// The tool and arguments for one action, in the screen pixels of `get_desktop_state`. A scroll is one notch: the
/// driver's `amount` is not honoured past one per call (Notepad moved 3 lines for amount 30 and for 100), so `perform`
/// repeats it.
fn tool_call(action: &InputAction) -> Result<(&'static str, Value), ComputerError> {
    Ok(match action {
        InputAction::Click {
            x,
            y,
            button,
            count,
        } => (
            "click",
            json!({"scope": "desktop", "x": x, "y": y, "count": count,
                   "button": match button { MouseButton::Left => "left", MouseButton::Right => "right" }}),
        ),
        InputAction::Drag { from, to } => (
            "drag",
            json!({"scope": "desktop", "from_x": from.0, "from_y": from.1, "to_x": to.0, "to_y": to.1}),
        ),
        InputAction::Scroll { x, y, steps } => (
            "scroll",
            json!({"scope": "desktop", "x": x, "y": y, "amount": 1,
                   "direction": if *steps >= 0 { "down" } else { "up" }}),
        ),
        InputAction::TypeText(text) => ("type_text", json!({"scope": "desktop", "text": text})),
        InputAction::Keys(keys) => {
            let (key, mods) = keys
                .split_last()
                .ok_or_else(|| backend("an empty key combination"))?;
            let mods = mods
                .iter()
                .map(|k| modifier_name(*k))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| ComputerError::Unsupported("a modifier this driver lacks".into()))?;
            let key = key_name(*key)
                .ok_or_else(|| ComputerError::Unsupported(format!("key {key:#x}")))?;
            (
                "press_key",
                json!({"scope": "desktop", "key": key, "modifiers": mods}),
            )
        }
    })
}

fn modifier_name(keysym: i32) -> Option<&'static str> {
    Some(match keysym {
        0xffe3 => "ctrl",
        0xffe1 => "shift",
        0xffe9 => "alt",
        0xffeb => "win",
        _ => return None,
    })
}

/// The driver's name for an X11 keysym (`keys.rs` is the other direction).
fn key_name(keysym: i32) -> Option<String> {
    let named = match keysym {
        0xff0d => "enter",
        0xff09 => "tab",
        0xff1b => "escape",
        0xff08 => "backspace",
        0xffff => "delete",
        0x20 => "space",
        0xff52 => "up",
        0xff54 => "down",
        0xff51 => "left",
        0xff53 => "right",
        0xff50 => "home",
        0xff57 => "end",
        0xff55 => "pageup",
        0xff56 => "pagedown",
        k @ 0xffbe..=0xffc9 => return Some(format!("f{}", k - 0xffbd)),
        k => return char::from_u32(k as u32).map(|c| c.to_string()),
    };
    Some(named.into())
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> Computer for CuaDriver<R, W> {
    async fn capture(&mut self) -> Result<Frame, ComputerError> {
        let r = self
            .call(
                "get_desktop_state",
                json!({"screenshot_format": "jpeg", "screenshot_quality": JPEG_QUALITY}),
            )
            .await?;
        let data = r["content"]
            .as_array()
            .and_then(|c| c.iter().find_map(|i| i["data"].as_str()))
            .ok_or_else(|| backend("get_desktop_state returned no image"))?;
        let jpeg = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(backend)?;
        let s = &r["structuredContent"];
        let size = |k: &str| s[k].as_u64().map(|v| v as u32).filter(|v| *v > 0);
        let (Some(width), Some(height), Some(screen_width), Some(screen_height)) = (
            size("screenshot_width"),
            size("screenshot_height"),
            size("screen_width"),
            size("screen_height"),
        ) else {
            return Err(backend("get_desktop_state gave no screen size"));
        };
        Ok(Frame {
            jpeg,
            width,
            height,
            screen_width,
            screen_height,
        })
    }

    async fn perform(&mut self, action: &InputAction) -> Result<(), ComputerError> {
        let (tool, args) = tool_call(action)?;
        let repeats = match action {
            InputAction::Scroll { steps, .. } => steps.unsigned_abs().clamp(1, MAX_SCROLL_STEPS),
            _ => 1,
        };
        for _ in 0..repeats {
            self.call(tool, args.clone()).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{duplex, split, DuplexStream, ReadHalf, WriteHalf};

    /// A fake driver: answers each request from `reply(method, params)` and returns the requests it saw.
    type Fake = CuaDriver<ReadHalf<DuplexStream>, WriteHalf<DuplexStream>>;

    fn serve(
        reply: impl Fn(&str, &Value) -> Value + Send + 'static,
    ) -> (Fake, tokio::task::JoinHandle<Vec<Value>>) {
        let (client, server) = duplex(1 << 20);
        let (crx, ctx) = split(client);
        let (srx, mut stx) = split(server);
        let task = tokio::spawn(async move {
            let mut seen = Vec::new();
            let mut lines = BufReader::new(srx).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&line).unwrap();
                seen.push(msg.clone());
                if msg.get("id").is_none() {
                    continue;
                }
                let mut out = json!({"jsonrpc": "2.0", "id": msg["id"]});
                let r = reply(msg["method"].as_str().unwrap(), &msg["params"]);
                let key = if r.get("code").is_some() {
                    "error"
                } else {
                    "result"
                };
                out[key] = r; // A notification first proves unrelated lines are skipped.
                let note = json!({"jsonrpc": "2.0", "method": "notifications/progress"});
                stx.write_all(format!("{note}\n{out}\n").as_bytes())
                    .await
                    .unwrap();
            }
            seen
        });
        (CuaDriver::over(crx, ctx), task)
    }

    fn ok_text(t: &str) -> Value {
        json!({"content": [{"type": "text", "text": t}], "structuredContent": {}})
    }

    #[tokio::test]
    async fn capture_returns_the_jpeg_and_both_sizes() {
        let (mut d, _) = serve(|_, _| {
            json!({"content": [{"type": "image", "mimeType": "image/jpeg", "data": "/9j/4A=="}],
                   "structuredContent": {"screenshot_width": 640, "screenshot_height": 400,
                                         "screen_width": 1280, "screen_height": 800}})
        });
        let f = d.capture().await.unwrap();
        assert_eq!(
            (f.width, f.height, f.screen_width, f.screen_height),
            (640, 400, 1280, 800)
        );
        assert_eq!(f.jpeg, [0xff, 0xd8, 0xff, 0xe0]);
    }

    #[tokio::test]
    async fn actions_are_sent_as_desktop_tool_calls_in_one_session() {
        let (mut d, task) = serve(|_, _| ok_text("sent"));
        d.handshake().await.unwrap();
        d.perform(&InputAction::Click {
            x: 5,
            y: 6,
            button: MouseButton::Right,
            count: 2,
        })
        .await
        .unwrap();
        d.perform(&InputAction::Scroll {
            x: 1,
            y: 2,
            steps: -3,
        })
        .await
        .unwrap();
        drop(d);
        let seen = task.await.unwrap();
        let calls: Vec<_> = seen
            .iter()
            .filter(|m| m["method"] == "tools/call")
            .collect();
        assert_eq!(calls[0]["params"]["name"], "click");
        let a = &calls[0]["params"]["arguments"];
        assert_eq!(
            (a["x"].as_u64(), a["y"].as_u64(), a["count"].as_u64()),
            (Some(5), Some(6), Some(2))
        );
        assert_eq!(
            (&a["button"], &a["scope"], &a["session"]),
            (&json!("right"), &json!("desktop"), &json!("kilat"))
        );
        let s = &calls[1]["params"]["arguments"];
        assert_eq!((&s["direction"], &s["amount"]), (&json!("up"), &json!(1)));
        assert_eq!(
            calls.len(),
            1 + 3,
            "a scroll of 3 steps is 3 one-notch calls"
        );
        assert!(seen
            .iter()
            .any(|m| m["method"] == "notifications/initialized"));
    }

    #[test]
    fn key_combos_map_to_driver_names() {
        let call = |k: Vec<i32>| tool_call(&InputAction::Keys(k)).unwrap().1;
        let c = call(vec![0xffe3, 0xffe1, 0x74]);
        assert_eq!(
            (&c["key"], &c["modifiers"]),
            (&json!("t"), &json!(["ctrl", "shift"]))
        );
        assert_eq!(call(vec![0xff0d])["key"], "enter");
        assert_eq!(call(vec![0xffbe])["key"], "f1");
        assert!(tool_call(&InputAction::Keys(vec![])).is_err());
        assert!(tool_call(&InputAction::Keys(vec![0x1008ff00, 0x61])).is_err());
    }

    #[tokio::test]
    async fn refusals_and_errors_name_the_tool_and_the_reason() {
        let (mut d, _) = serve(|_, p| match p["name"].as_str() {
            Some("click") => {
                json!({"content": [], "structuredContent": {"refusal": {"code": "stale", "message": "old capture"}}})
            }
            Some("type_text") => {
                json!({"isError": true, "content": [{"type": "text", "text": "no focus"}]})
            }
            _ => json!({"code": -32000, "message": "turn in progress"}),
        });
        let click = InputAction::Click {
            x: 0,
            y: 0,
            button: MouseButton::Left,
            count: 1,
        };
        let e = d.perform(&click).await.unwrap_err().to_string();
        assert!(
            e.contains("click refused") && e.contains("old capture"),
            "{e}"
        );
        let e = d
            .perform(&InputAction::TypeText("x".into()))
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("type_text") && e.contains("no focus"), "{e}");
        let e = d
            .perform(&InputAction::Drag {
                from: (0, 0),
                to: (1, 1),
            })
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("turn in progress"), "{e}");
    }

    #[tokio::test]
    async fn a_closed_driver_is_an_error_not_a_hang() {
        let (client, server) = duplex(64);
        drop(server);
        let (rx, tx) = split(client);
        let mut d = CuaDriver::over(rx, tx);
        assert!(d.capture().await.is_err());
    }
}
