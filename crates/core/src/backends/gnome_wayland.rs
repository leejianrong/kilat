// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! GNOME Wayland backend: XDG ScreenCast + RemoteDesktop portals, frames over PipeWire (ADR-0003).

use std::io::Cursor;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ashpd::desktop::remote_desktop::{
    Axis, DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions,
};
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, Session};
use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;
use pipewire as pw;
use pw::{properties::properties, spa};

use crate::computer::{Computer, ComputerError, Frame, InputAction, MouseButton};
use crate::keys::keysym_for;

const BTN_LEFT: i32 = 0x110;
const BTN_RIGHT: i32 = 0x111;
const FRAME_WAIT: Duration = Duration::from_secs(3);
// Toolkits (GTK) ignore a click that follows a single instant pointer jump and drop keys sent before
// focus settles. Measured in the headless test environment (docs/adr/0003 consequences).
const HOVER_STEP: Duration = Duration::from_millis(60);
const CLICK_HOLD: Duration = Duration::from_millis(60);
const POST_CLICK: Duration = Duration::from_millis(250);
const DRAG_STEPS: u32 = 8;
const KEY_GAP: Duration = Duration::from_millis(12);
const KEYBOARD_SETTLE: Duration = Duration::from_millis(100);
// VoidSymbol: types nothing, but absorbs the key GNOME drops first in every fresh session.
const KEYSYM_WARMUP: i32 = 0xff_ffff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PixFmt {
    Bgrx,
    Rgbx,
}

pub(super) struct RawFrame {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) stride: usize,
    pub(super) fmt: PixFmt,
    pub(super) data: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    latest: Option<RawFrame>,
    seq: u64,
    error: Option<String>,
}

type SharedPair = Arc<(Mutex<Shared>, Condvar)>;

pub struct GnomeWayland {
    rd: RemoteDesktop,
    session: Session<RemoteDesktop>,
    node_id: u32,
    logical: Option<(u32, u32)>,
    shared: SharedPair,
    restore_token: Option<String>,
    keyboard_ready: bool,
}

fn perm(e: ashpd::Error) -> ComputerError {
    ComputerError::PermissionDenied(format!(
        "portal request failed or was denied ({e}). Check that xdg-desktop-portal and \
         xdg-desktop-portal-gnome are running and allow screen sharing and remote control"
    ))
}

impl GnomeWayland {
    /// Open a combined ScreenCast + RemoteDesktop session. With a valid `restore_token` the
    /// portal reuses earlier consent and shows no dialog.
    pub async fn open(restore_token: Option<&str>) -> Result<Self, ComputerError> {
        let rd = RemoteDesktop::new().await.map_err(perm)?;
        let sc = Screencast::new().await.map_err(perm)?;
        let session = rd.create_session(Default::default()).await.map_err(perm)?;
        rd.select_devices(
            &session,
            SelectDevicesOptions::default()
                .set_devices(DeviceType::KEYBOARD | DeviceType::POINTER)
                .set_persist_mode(PersistMode::ExplicitlyRevoked)
                .set_restore_token(restore_token),
        )
        .await
        .map_err(perm)?;
        sc.select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_cursor_mode(CursorMode::EMBEDDED)
                .set_sources(SourceType::MONITOR)
                .set_multiple(false),
        )
        .await
        .map_err(perm)?;
        let started = rd
            .start(&session, None, Default::default())
            .await
            .map_err(perm)?
            .response()
            .map_err(perm)?;
        let granted = started.devices();
        if !granted.contains(DeviceType::KEYBOARD | DeviceType::POINTER) {
            return Err(ComputerError::PermissionDenied(
                "remote interaction was not granted. Turn on 'Allow Remote Interaction' in the dialog \
                 (delete the saved portal token to be asked again)"
                    .into(),
            ));
        }
        let stream = started
            .streams()
            .first()
            .ok_or_else(|| ComputerError::Backend("portal returned no screen stream".into()))?
            .to_owned();
        let new_token = started.restore_token().map(str::to_owned);
        let logical = stream
            .size()
            .and_then(|(w, h)| Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?)));
        let fd = sc
            .open_pipe_wire_remote(&session, Default::default())
            .await
            .map_err(perm)?;
        let node_id = stream.pipe_wire_node_id();

        let shared: SharedPair = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let thread_shared = shared.clone();
        std::thread::Builder::new()
            .name("kilat-pipewire".into())
            .spawn(move || {
                if let Err(e) = run_pipewire(fd, node_id, &thread_shared) {
                    let (lock, cv) = &*thread_shared;
                    lock.lock().unwrap().error = Some(e.to_string());
                    cv.notify_all();
                }
            })
            .map_err(|e| ComputerError::Backend(e.to_string()))?;

        Ok(Self {
            rd,
            session,
            node_id,
            logical,
            shared,
            restore_token: new_token,
            keyboard_ready: false,
        })
    }

    /// Token to store and pass to the next `open` so consent persists.
    pub fn restore_token(&self) -> Option<&str> {
        self.restore_token.as_deref()
    }

    async fn key_event(&self, keysym: i32, state: KeyState) -> Result<(), ComputerError> {
        self.rd
            .notify_keyboard_keysym(&self.session, keysym, state, Default::default())
            .await
            .map_err(backend_err)?;
        tokio::time::sleep(KEY_GAP).await;
        Ok(())
    }

    async fn button_event(&self, code: i32, state: KeyState) -> Result<(), ComputerError> {
        self.rd
            .notify_pointer_button(&self.session, code, state, Default::default())
            .await
            .map_err(backend_err)?;
        tokio::time::sleep(CLICK_HOLD).await;
        Ok(())
    }

    async fn move_to(&self, x: u32, y: u32) -> Result<(), ComputerError> {
        self.rd
            .notify_pointer_motion_absolute(
                &self.session,
                self.node_id,
                f64::from(x),
                f64::from(y),
                Default::default(),
            )
            .await
            .map_err(backend_err)
    }

    /// Approach in steps so the toolkit sees pointer enter and hover before any press.
    async fn hover(&self, x: u32, y: u32) -> Result<(), ComputerError> {
        for back in [24u32, 8, 0] {
            self.move_to(x.saturating_sub(back), y).await?;
            tokio::time::sleep(HOVER_STEP).await;
        }
        Ok(())
    }

    async fn warm_up_keyboard(&mut self) -> Result<(), ComputerError> {
        if !self.keyboard_ready {
            // GNOME 46 drops the first key event of every fresh RemoteDesktop session (seen via
            // the portal and via Mutter's own API; Shift, Pause and F24 did not absorb it).
            // A VoidSymbol tap takes the hit so the first real character lands.
            self.key_event(KEYSYM_WARMUP, KeyState::Pressed).await?;
            self.key_event(KEYSYM_WARMUP, KeyState::Released).await?;
            tokio::time::sleep(KEYBOARD_SETTLE).await;
            self.keyboard_ready = true;
        }
        Ok(())
    }
}

fn backend_err(e: ashpd::Error) -> ComputerError {
    ComputerError::Backend(e.to_string())
}

impl Computer for GnomeWayland {
    async fn capture(&mut self) -> Result<Frame, ComputerError> {
        let shared = self.shared.clone();
        let logical = self.logical;
        tokio::task::spawn_blocking(move || {
            let (lock, cv) = &*shared;
            let g = lock.lock().unwrap();
            let start_seq = g.seq;
            // GNOME only sends frames on screen damage, so a quiet screen may never advance
            // `seq`. Wait briefly for a fresh frame, then fall back to the latest one.
            let (mut g, _) = cv
                .wait_timeout_while(g, FRAME_WAIT, |s| s.seq == start_seq && s.error.is_none())
                .unwrap();
            if g.latest.is_none() {
                let why = g
                    .error
                    .take()
                    .unwrap_or_else(|| "no frame arrived from PipeWire".into());
                return Err(ComputerError::Backend(why));
            }
            let raw = g.latest.as_ref().unwrap();
            encode(raw, logical)
        })
        .await
        .map_err(|e| ComputerError::Backend(e.to_string()))?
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
                let code = match button {
                    MouseButton::Left => BTN_LEFT,
                    MouseButton::Right => BTN_RIGHT,
                };
                for _ in 0..*count {
                    self.button_event(code, KeyState::Pressed).await?;
                    self.button_event(code, KeyState::Released).await?;
                }
                tokio::time::sleep(POST_CLICK).await;
            }
            InputAction::Drag { from, to } => {
                self.hover(from.0, from.1).await?;
                self.button_event(BTN_LEFT, KeyState::Pressed).await?;
                for i in 1..=DRAG_STEPS {
                    let lerp = |a: u32, b: u32| {
                        (i64::from(a)
                            + (i64::from(b) - i64::from(a)) * i64::from(i) / i64::from(DRAG_STEPS))
                            as u32
                    };
                    self.move_to(lerp(from.0, to.0), lerp(from.1, to.1)).await?;
                    tokio::time::sleep(HOVER_STEP).await;
                }
                self.button_event(BTN_LEFT, KeyState::Released).await?;
                tokio::time::sleep(POST_CLICK).await;
            }
            InputAction::Scroll { x, y, steps } => {
                self.hover(*x, *y).await?;
                self.rd
                    .notify_pointer_axis_discrete(
                        &self.session,
                        Axis::Vertical,
                        *steps,
                        Default::default(),
                    )
                    .await
                    .map_err(backend_err)?;
                tokio::time::sleep(POST_CLICK).await;
            }
            InputAction::TypeText(text) => {
                self.warm_up_keyboard().await?;
                for c in text.chars() {
                    let sym = keysym_for(c);
                    self.key_event(sym, KeyState::Pressed).await?;
                    self.key_event(sym, KeyState::Released).await?;
                }
            }
            InputAction::Keys(keys) => {
                self.warm_up_keyboard().await?;
                for k in keys {
                    self.key_event(*k, KeyState::Pressed).await?;
                }
                for k in keys.iter().rev() {
                    self.key_event(*k, KeyState::Released).await?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn encode(raw: &RawFrame, logical: Option<(u32, u32)>) -> Result<Frame, ComputerError> {
    let (w, h) = (raw.width as usize, raw.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in 0..h {
        let line = raw
            .data
            .get(row * raw.stride..row * raw.stride + w * 4)
            .ok_or_else(|| ComputerError::Backend("short frame buffer".into()))?;
        for px in line.as_chunks::<4>().0 {
            match raw.fmt {
                PixFmt::Bgrx => rgb.extend_from_slice(&[px[2], px[1], px[0]]),
                PixFmt::Rgbx => rgb.extend_from_slice(&[px[0], px[1], px[2]]),
            }
        }
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), 80)
        .encode(&rgb, raw.width, raw.height, ExtendedColorType::Rgb8)
        .map_err(|e| ComputerError::Backend(e.to_string()))?;
    let (screen_width, screen_height) = logical.unwrap_or((raw.width, raw.height));
    Ok(Frame {
        jpeg,
        width: raw.width,
        height: raw.height,
        screen_width,
        screen_height,
    })
}

struct StreamState {
    fmt: spa::param::video::VideoInfoRaw,
    shared: SharedPair,
}

fn run_pipewire(fd: OwnedFd, node_id: u32, shared: &SharedPair) -> Result<(), pw::Error> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopBox::new(None)?;
    let context = pw::context::ContextBox::new(mainloop.loop_(), None)?;
    let core = context.connect_fd(fd, None)?;
    let stream = pw::stream::StreamBox::new(
        &core,
        "kilat-capture",
        properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
        },
    )?;
    let state = StreamState {
        fmt: Default::default(),
        shared: shared.clone(),
    };
    let _listener = stream
        .add_local_listener_with_user_data(state)
        .param_changed(|_, st, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let Ok((mt, ms)) = spa::param::format_utils::parse_format(param) else {
                return;
            };
            if mt != spa::param::format::MediaType::Video
                || ms != spa::param::format::MediaSubtype::Raw
            {
                return;
            }
            let _ = st.fmt.parse(param);
        })
        .process(|stream, st| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let datas = buffer.datas_mut();
            let Some(d) = datas.first_mut() else { return };
            let size = st.fmt.size();
            let fmt = match st.fmt.format() {
                spa::param::video::VideoFormat::BGRx | spa::param::video::VideoFormat::BGRA => {
                    PixFmt::Bgrx
                }
                spa::param::video::VideoFormat::RGBx | spa::param::video::VideoFormat::RGBA => {
                    PixFmt::Rgbx
                }
                _ => return,
            };
            let stride = usize::try_from(d.chunk().stride()).unwrap_or(0);
            let chunk_size = d.chunk().size() as usize;
            let Some(bytes) = d.data() else { return };
            if size.width == 0 || stride == 0 || bytes.len() < chunk_size {
                return;
            }
            let raw = RawFrame {
                width: size.width,
                height: size.height,
                stride,
                fmt,
                data: bytes[..chunk_size].to_vec(),
            };
            let (lock, cv) = &*st.shared;
            let mut g = lock.lock().unwrap();
            g.latest = Some(raw);
            g.seq += 1;
            cv.notify_all();
        })
        .register()?;

    let obj = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaType,
            Id,
            spa::param::format::MediaType::Video
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaSubtype,
            Id,
            spa::param::format::MediaSubtype::Raw
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            spa::param::video::VideoFormat::BGRx,
            spa::param::video::VideoFormat::BGRx,
            spa::param::video::VideoFormat::RGBx,
            spa::param::video::VideoFormat::BGRA,
            spa::param::video::VideoFormat::RGBA,
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            spa::utils::Rectangle {
                width: 1920,
                height: 1080
            },
            spa::utils::Rectangle {
                width: 1,
                height: 1
            },
            spa::utils::Rectangle {
                width: 8192,
                height: 8192
            }
        ),
    );
    let values: Vec<u8> = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(obj),
    )
    .map_err(|_| pw::Error::CreationFailed)?
    .0
    .into_inner();
    let mut params = [spa::pod::Pod::from_bytes(&values).ok_or(pw::Error::CreationFailed)?];
    stream.connect(
        spa::utils::Direction::Input,
        Some(node_id),
        pw::stream::StreamFlags::AUTOCONNECT
            | pw::stream::StreamFlags::MAP_BUFFERS
            | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    )?;
    mainloop.run();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_bgrx_to_jpeg_with_logical_size() {
        let raw = RawFrame {
            width: 2,
            height: 2,
            stride: 8,
            fmt: PixFmt::Bgrx,
            data: vec![0; 16],
        };
        let f = encode(&raw, Some((4, 4))).unwrap();
        assert_eq!((f.width, f.height, f.screen_width), (2, 2, 4));
        assert_eq!(&f.jpeg[..2], &[0xff, 0xd8]);
    }
}
