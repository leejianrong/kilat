// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! X11 backend: the root window through GetImage, input through the XTEST extension (ADR-0003, slice V5).
//! No consent dialog exists on X11, so `open` just connects to `$DISPLAY`.

use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat, Keycode, Keysym};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::pixels::{encode, PixFmt, RawFrame};
use crate::computer::{Computer, ComputerError, Frame, InputAction, MouseButton};
use crate::keys::keysym_for;

const HOVER_STEP: Duration = Duration::from_millis(60);
const POST_CLICK: Duration = Duration::from_millis(250);
const DRAG_STEPS: u32 = 8;
const KEY_GAP: Duration = Duration::from_millis(12);

// X protocol event codes and buttons that XTEST fakes.
const KEY_PRESS: u8 = 2;
const KEY_RELEASE: u8 = 3;
const BUTTON_PRESS: u8 = 4;
const BUTTON_RELEASE: u8 = 5;
const MOTION_NOTIFY: u8 = 6;
const SHIFT_L: Keysym = 0xffe1;

pub struct X11 {
    conn: RustConnection,
    root: u32,
    width: u16,
    height: u16,
    /// Keysyms per keycode in the mapping, and the first keycode, read once at open.
    map: Vec<Vec<Keysym>>,
    min_keycode: Keycode,
}

fn err(e: impl std::fmt::Display) -> ComputerError {
    ComputerError::Backend(e.to_string())
}

impl X11 {
    /// Connects to `$DISPLAY`.
    pub fn open() -> Result<Self, ComputerError> {
        Self::open_display(None)
    }

    pub fn open_display(display: Option<&str>) -> Result<Self, ComputerError> {
        let (conn, screen_num) = RustConnection::connect(display).map_err(|e| {
            ComputerError::Unsupported(format!(
                "cannot connect to the X server (is DISPLAY set?): {e}"
            ))
        })?;
        let screen = &conn.setup().roots[screen_num];
        let (root, width, height) = (screen.root, screen.width_in_pixels, screen.height_in_pixels);
        if screen.root_depth != 24 && screen.root_depth != 32 {
            return Err(ComputerError::Unsupported(format!(
                "root depth {} is not supported (24 or 32 needed)",
                screen.root_depth
            )));
        }
        conn.xtest_get_version(2, 2)
            .map_err(err)?
            .reply()
            .map_err(|e| {
                ComputerError::Unsupported(format!("the X server has no XTEST extension: {e}"))
            })?;
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let m = conn
            .get_keyboard_mapping(min, max - min + 1)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let per = usize::from(m.keysyms_per_keycode);
        let map = m.keysyms.chunks(per).map(<[Keysym]>::to_vec).collect();
        Ok(X11 {
            conn,
            root,
            width,
            height,
            map,
            min_keycode: min,
        })
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<(), ComputerError> {
        self.conn
            .xtest_fake_input(kind, detail, 0, self.root, x, y, 0)
            .map_err(err)?;
        self.conn.flush().map_err(err)
    }

    fn move_to(&self, x: u32, y: u32) -> Result<(), ComputerError> {
        self.fake(
            MOTION_NOTIFY,
            0,
            x.min(i16::MAX as u32) as i16,
            y.min(i16::MAX as u32) as i16,
        )
    }

    async fn hover(&self, x: u32, y: u32) -> Result<(), ComputerError> {
        self.move_to(x, y)?;
        tokio::time::sleep(HOVER_STEP).await;
        Ok(())
    }

    fn button(&self, button: u8, press: bool) -> Result<(), ComputerError> {
        self.fake(
            if press { BUTTON_PRESS } else { BUTTON_RELEASE },
            button,
            0,
            0,
        )
    }

    fn keycode(&self, sym: Keysym, column: usize) -> Option<Keycode> {
        let i = self
            .map
            .iter()
            .position(|row| row.get(column) == Some(&sym))?;
        Some(self.min_keycode + i as u8)
    }

    /// The keycode for a keysym and whether Shift must be held with it. A keysym the layout lacks (most non-Latin text)
    /// is bound to a spare keycode for the moment it is typed.
    fn resolve(&self, sym: Keysym) -> Option<(Keycode, bool)> {
        self.keycode(sym, 0)
            .map(|k| (k, false))
            .or_else(|| self.keycode(sym, 1).map(|k| (k, true)))
    }

    async fn press_keys(
        &self,
        syms: &[Keysym],
        reverse_release: bool,
    ) -> Result<(), ComputerError> {
        let mut held: Vec<Keycode> = Vec::new();
        let mut shift_added = false;
        for &sym in syms {
            let (code, shift) = self.keycode_for(sym).await?;
            if shift && !shift_added && self.resolve(SHIFT_L).is_some() {
                let (sc, _) = self.resolve(SHIFT_L).expect("checked");
                self.fake(KEY_PRESS, sc, 0, 0)?;
                held.push(sc);
                shift_added = true;
            }
            self.fake(KEY_PRESS, code, 0, 0)?;
            held.push(code);
            tokio::time::sleep(KEY_GAP).await;
        }
        let order: Vec<Keycode> = if reverse_release {
            held.iter().rev().copied().collect()
        } else {
            held
        };
        for code in order {
            self.fake(KEY_RELEASE, code, 0, 0)?;
        }
        Ok(())
    }

    async fn keycode_for(&self, sym: Keysym) -> Result<(Keycode, bool), ComputerError> {
        if let Some(found) = self.resolve(sym) {
            return Ok(found);
        }
        // Borrow the last keycode for this keysym, then put the old mapping back.
        let code = self.conn.setup().max_keycode;
        let per = self.map.first().map_or(1, Vec::len).max(1);
        let mut row = vec![0; per];
        // Both columns, or the server folds a lone keysym to lower case when it is unshifted.
        row[0] = sym;
        if per > 1 {
            row[1] = sym;
        }
        self.conn
            .change_keyboard_mapping(1, code, per as u8, &row)
            .map_err(err)?;
        self.conn.sync().map_err(err)?;
        // Clients learn of the new mapping by an event; give them a moment before the key is pressed.
        tokio::time::sleep(KEY_GAP * 2).await;
        Ok((code, false))
    }

    fn restore_borrowed(&self) -> Result<(), ComputerError> {
        let code = self.conn.setup().max_keycode;
        let i = usize::from(code - self.min_keycode);
        if let Some(row) = self.map.get(i) {
            self.conn
                .change_keyboard_mapping(1, code, row.len() as u8, row)
                .map_err(err)?;
            self.conn.sync().map_err(err)?;
        }
        Ok(())
    }
}

impl Computer for X11 {
    async fn capture(&mut self) -> Result<Frame, ComputerError> {
        let img = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                0,
                0,
                self.width,
                self.height,
                !0,
            )
            .map_err(err)?
            .reply()
            .map_err(err)?;
        // 24-bit depth comes back as 32 bits per pixel, blue first on little-endian servers.
        let (w, h) = (u32::from(self.width), u32::from(self.height));
        let raw = RawFrame {
            width: w,
            height: h,
            stride: w as usize * 4,
            fmt: PixFmt::Bgrx,
            data: img.data,
        };
        encode(&raw, Some((w, h)))
    }

    async fn perform(&mut self, action: &InputAction) -> Result<(), ComputerError> {
        match action {
            InputAction::Click {
                x,
                y,
                button,
                count,
            } => {
                self.hover(*x, *y).await?;
                let b = match button {
                    MouseButton::Left => 1,
                    MouseButton::Right => 3,
                };
                for _ in 0..*count {
                    self.button(b, true)?;
                    self.button(b, false)?;
                }
                tokio::time::sleep(POST_CLICK).await;
            }
            InputAction::Drag { from, to } => {
                self.hover(from.0, from.1).await?;
                self.button(1, true)?;
                for i in 1..=DRAG_STEPS {
                    let lerp = |a: u32, b: u32| {
                        (i64::from(a)
                            + (i64::from(b) - i64::from(a)) * i64::from(i) / i64::from(DRAG_STEPS))
                            as u32
                    };
                    self.move_to(lerp(from.0, to.0), lerp(from.1, to.1))?;
                    tokio::time::sleep(HOVER_STEP).await;
                }
                self.button(1, false)?;
                tokio::time::sleep(POST_CLICK).await;
            }
            InputAction::Scroll { x, y, steps } => {
                self.hover(*x, *y).await?;
                // Buttons 4 and 5 are wheel up and down.
                let b = if *steps >= 0 { 5 } else { 4 };
                for _ in 0..steps.unsigned_abs() {
                    self.button(b, true)?;
                    self.button(b, false)?;
                }
                tokio::time::sleep(POST_CLICK).await;
            }
            InputAction::TypeText(text) => {
                for c in text.chars() {
                    self.press_keys(&[keysym_for(c) as u32], true).await?;
                }
                self.restore_borrowed()?;
            }
            InputAction::Keys(keys) => {
                let syms: Vec<Keysym> = keys.iter().map(|k| *k as u32).collect();
                self.press_keys(&syms, true).await?;
                self.restore_borrowed()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use x11rb::protocol::xproto::{CreateWindowAux, EventMask, WindowClass};
    use x11rb::protocol::Event;

    /// A private X server on a free display number, killed on drop. None if Xvfb is not installed.
    struct Xvfb(Child, String);

    impl Xvfb {
        fn start() -> Option<Xvfb> {
            let mut child = match Command::new("Xvfb")
                .args([
                    "-displayfd",
                    "1",
                    "-screen",
                    "0",
                    "800x600x24",
                    "-nolisten",
                    "tcp",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(c) => c,
                Err(_) => {
                    assert!(
                        std::env::var_os("KILAT_REQUIRE_XVFB").is_none(),
                        "Xvfb is required here but not installed"
                    );
                    eprintln!("skipped: Xvfb is not installed");
                    return None;
                }
            };
            let mut line = String::new();
            BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut line)
                .unwrap();
            Some(Xvfb(child, format!(":{}", line.trim())))
        }
    }

    impl Drop for Xvfb {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A window at (100,100), 200x200, red, that reports the input it receives. Another client, like a real app.
    fn watcher(display: &str) -> (RustConnection, Vec<Vec<Keysym>>, u8) {
        let (c, n) = RustConnection::connect(Some(display)).unwrap();
        let screen = &c.setup().roots[n];
        let win = c.generate_id().unwrap();
        c.create_window(
            x11rb::COPY_FROM_PARENT as u8,
            win,
            screen.root,
            100,
            100,
            200,
            200,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(0x00ff_0000)
                .event_mask(
                    EventMask::KEY_PRESS
                        | EventMask::BUTTON_PRESS
                        | EventMask::BUTTON_RELEASE
                        | EventMask::BUTTON1_MOTION,
                ),
        )
        .unwrap();
        c.map_window(win).unwrap();
        c.sync().unwrap();
        let (min, max) = (c.setup().min_keycode, c.setup().max_keycode);
        let m = c
            .get_keyboard_mapping(min, max - min + 1)
            .unwrap()
            .reply()
            .unwrap();
        let map = m
            .keysyms
            .chunks(usize::from(m.keysyms_per_keycode))
            .map(<[Keysym]>::to_vec)
            .collect();
        (c, map, min)
    }

    #[tokio::test]
    async fn every_key_name_the_model_can_use_has_a_keycode() {
        let Some(x) = Xvfb::start() else { return };
        let pc = X11::open_display(Some(&x.1)).unwrap();
        let names = "enter return tab escape esc backspace delete space up down left right home end pageup pagedown \
                     f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12 ctrl+a shift+tab alt+f4 super+l";
        for name in names.split_whitespace() {
            for sym in crate::keys::parse_combo(name).unwrap() {
                assert!(
                    pc.resolve(sym as u32).is_some(),
                    "{name}: keysym {sym:#x} has no keycode"
                );
            }
        }
    }

    #[tokio::test]
    async fn captures_the_screen_and_injects_clicks_and_keys() {
        let Some(x) = Xvfb::start() else { return };
        let (watch, map, min) = watcher(&x.1);
        let mut pc = X11::open_display(Some(&x.1)).unwrap();

        // Capture is the real screen: right size, and the watcher's red window where it was put.
        let frame = pc.capture().await.unwrap();
        assert_eq!(
            (frame.width, frame.height, frame.screen_width),
            (800, 600, 800)
        );
        let img = image::load_from_memory(&frame.jpeg).unwrap().to_rgb8();
        let red = img.get_pixel(200, 200).0;
        assert!(red[0] > 200 && red[1] < 60 && red[2] < 60, "{red:?}");
        assert!(
            img.get_pixel(50, 50).0.iter().all(|c| *c < 30),
            "outside the window is the black root"
        );

        // A right click at (150,160) arrives in window coordinates (50,60) as button 3.
        pc.perform(&InputAction::Click {
            x: 150,
            y: 160,
            button: MouseButton::Right,
            count: 1,
        })
        .await
        .unwrap();
        // Scrolling down two steps is two presses of button 5.
        pc.perform(&InputAction::Scroll {
            x: 150,
            y: 160,
            steps: 2,
        })
        .await
        .unwrap();
        // Text with an upper-case letter needs Shift; a chord presses modifiers first.
        pc.perform(&InputAction::TypeText("aB".into()))
            .await
            .unwrap();
        pc.perform(&InputAction::Keys(vec![0xffe3, 'a' as i32]))
            .await
            .unwrap();
        watch.sync().unwrap();

        let mut presses = Vec::new();
        let mut buttons = Vec::new();
        while let Some(ev) = watch.poll_for_event().unwrap() {
            match ev {
                Event::ButtonPress(b) => buttons.push((b.detail, b.event_x, b.event_y)),
                Event::KeyPress(k) => presses.push(map[usize::from(k.detail - min)][0]),
                _ => {}
            }
        }
        assert_eq!(buttons, vec![(3, 50, 60), (5, 50, 60), (5, 50, 60)]);
        // a, Shift, b (the server reports the base keysym), then ctrl, a.
        assert_eq!(presses, vec![0x61, SHIFT_L, 0x62, 0xffe3, 0x61]);
    }

    #[tokio::test]
    async fn a_drag_presses_at_the_start_moves_through_the_path_and_releases_at_the_end() {
        let Some(x) = Xvfb::start() else { return };
        let (watch, ..) = watcher(&x.1);
        let mut pc = X11::open_display(Some(&x.1)).unwrap();
        pc.perform(&InputAction::Drag {
            from: (120, 130),
            to: (280, 250),
        })
        .await
        .unwrap();
        watch.sync().unwrap();
        let (mut press, mut release, mut moves) = (None, None, Vec::new());
        while let Some(ev) = watch.poll_for_event().unwrap() {
            match ev {
                Event::ButtonPress(b) => press = Some((b.detail, b.event_x, b.event_y)),
                Event::ButtonRelease(b) => release = Some((b.detail, b.event_x, b.event_y)),
                Event::MotionNotify(m) => moves.push((m.event_x, m.event_y)),
                _ => {}
            }
        }
        assert_eq!(press, Some((1, 20, 30)));
        assert_eq!(release, Some((1, 180, 150)));
        assert_eq!(moves.len(), DRAG_STEPS as usize, "{moves:?}");
        assert!(moves.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
        assert_eq!(moves.last(), Some(&(180, 150)));
    }
}
