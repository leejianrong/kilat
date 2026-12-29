// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! The daemon's local endpoint (ADR-0002): a Unix socket on Unix, a named pipe on Windows. Both are named by a path;
//! on Windows the path is turned into a pipe name, so every caller keeps passing the same `socket_path()`.

#[cfg(unix)]
use std::{io, path::Path};

#[cfg(unix)]
pub use tokio::net::UnixStream as Stream;

/// Connects to the endpoint at `path`.
#[cfg(unix)]
pub async fn connect(path: &Path) -> io::Result<Stream> {
    Stream::connect(path).await
}

/// Binds the endpoint at `path`, readable and writable by the current user only (mode 0600).
#[cfg(unix)]
pub fn listen(path: &Path) -> io::Result<tokio::net::UnixListener> {
    use std::os::unix::fs::PermissionsExt;
    let listener = tokio::net::UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Removes what a stopped daemon left behind.
#[cfg(unix)]
pub fn cleanup(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(windows)]
pub use windows::{cleanup, connect, listen, Stream};

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::io;
    use std::path::Path;
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };
    use windows_sys::Win32::Foundation::{LocalFree, ERROR_PIPE_BUSY};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

    pub type Stream = NamedPipeClient;

    /// `\\.\pipe\kilat-` plus the path with every non-alphanumeric character replaced, so two paths never share a pipe.
    fn pipe_name(path: &Path) -> String {
        let tail: String = path
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        format!(r"\\.\pipe\kilat-{tail}")
    }

    pub async fn connect(path: &Path) -> io::Result<Stream> {
        let name = pipe_name(path);
        loop {
            match ClientOptions::new().open(&name) {
                // Every instance is serving someone: wait for the listener to open the next one.
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                    tokio::time::sleep(Duration::from_millis(20)).await
                }
                other => return other,
            }
        }
    }

    /// Creates one pipe instance. The security descriptor grants access to the pipe's owner only; the default would
    /// let every local user read from it. `first` makes creation fail if another process already holds the name.
    fn instance(name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let sddl: Vec<u16> = "D:P(A;;GA;;;OW)\0".encode_utf16().collect();
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: `sddl` is NUL-terminated and outlives the call; `descriptor` is freed below on every path.
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if converted == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        // SAFETY: `attrs` points at a valid descriptor until the LocalFree below; the pipe copies it on creation.
        let made = unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .create_with_security_attributes_raw(name, &mut attrs as *mut _ as *mut c_void)
        };
        unsafe { LocalFree(descriptor) };
        made
    }

    pub struct Listener {
        name: String,
        next: NamedPipeServer,
    }

    pub fn listen(path: &Path) -> io::Result<Listener> {
        let name = pipe_name(path);
        let next = instance(&name, true)?;
        Ok(Listener { name, next })
    }

    impl axum::serve::Listener for Listener {
        type Io = NamedPipeServer;
        type Addr = String;

        async fn accept(&mut self) -> (Self::Io, Self::Addr) {
            loop {
                if self.next.connect().await.is_ok() {
                    // Open the next instance before handing this one over, so a client never finds no pipe.
                    if let Ok(fresh) = instance(&self.name, false) {
                        return (std::mem::replace(&mut self.next, fresh), self.name.clone());
                    }
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }

        fn local_addr(&self) -> io::Result<Self::Addr> {
            Ok(self.name.clone())
        }
    }

    /// A pipe disappears with its last handle, so there is nothing to remove.
    pub fn cleanup(_: &Path) {}
}

#[cfg(windows)]
compile_error!("deliberate Windows-only break, KIL-53 check");
