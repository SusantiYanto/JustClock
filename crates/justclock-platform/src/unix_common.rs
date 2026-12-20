#![cfg(unix)]

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::error::PlatformError;
use crate::host::PlatformEvent;

pub(crate) const OPEN_SETTINGS_CONTROL: &str = "__JUSTCLOCK_OPEN_SETTINGS__";

/// Resolves a per-user writable runtime directory for the single-instance lock & IPC socket.
#[must_use]
pub fn runtime_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR")
        && !xdg.trim().is_empty()
    {
        let p = PathBuf::from(xdg);
        if p.is_dir() {
            return p;
        }
    }
    std::env::temp_dir()
}

#[must_use]
pub fn lock_file_path() -> PathBuf {
    runtime_dir().join("justclock-v1.lock")
}

#[must_use]
pub fn ipc_socket_path() -> PathBuf {
    runtime_dir().join("justclock-v1.sock")
}

/// Advisory `flock`-backed single-instance guard for Linux & macOS.
/// Automatically released by the OS kernel even on unexpected termination.
#[derive(Debug)]
pub struct SingleInstanceGuard {
    _file: File,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Result<Self, PlatformError> {
        Self::acquire_at(&lock_file_path())
    }

    pub(crate) fn acquire_at(path: &std::path::Path) -> Result<Self, PlatformError> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        // SAFETY: `file.as_raw_fd()` is a valid open file descriptor owned by `file`.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EWOULDBLOCK)
                || err.raw_os_error() == Some(libc::EAGAIN)
            {
                return Err(PlatformError::AlreadyRunning);
            }
            return Err(PlatformError::Io(err));
        }
        Ok(Self { _file: file })
    }
}

/// Thread-safe event mailbox shared across the IPC listener, tray menu thread, and UI host.
#[derive(Clone)]
pub(crate) struct EventMailbox {
    inner: Arc<(Mutex<Vec<PlatformEvent>>, Condvar)>,
    on_wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl EventMailbox {
    pub(crate) fn new(on_wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        Self {
            inner: Arc::new((Mutex::new(Vec::new()), Condvar::new())),
            on_wake,
        }
    }

    pub(crate) fn push(&self, event: PlatformEvent) {
        if let Ok(mut queue) = self.inner.0.lock() {
            queue.push(event);
            self.inner.1.notify_all();
        }
        if let Some(wake) = &self.on_wake {
            wake();
        }
    }

    #[allow(dead_code)]
    pub(crate) fn has_pending(&self) -> bool {
        self.inner
            .0
            .lock()
            .is_ok_and(|queue| !queue.is_empty())
    }

    pub(crate) fn drain(&self) -> Vec<PlatformEvent> {
        if let Ok(mut queue) = self.inner.0.lock() {
            std::mem::take(&mut *queue)
        } else {
            Vec::new()
        }
    }

    #[allow(dead_code)]
    pub(crate) fn wait_and_drain(&self, timeout: Duration) -> Vec<PlatformEvent> {
        let Ok(mut guard) = self.inner.0.lock() else {
            return Vec::new();
        };
        if guard.is_empty() && !timeout.is_zero() {
            let Ok((g, _)) = self.inner.1.wait_timeout(guard, timeout) else {
                return Vec::new();
            };
            guard = g;
        }
        std::mem::take(&mut *guard)
    }
}

/// Lightweight background Unix Domain Socket IPC server receiving live Settings updates.
#[derive(Debug)]
pub(crate) struct UnixIpcServer {
    socket_path: PathBuf,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl UnixIpcServer {
    pub(crate) fn start(mailbox: EventMailbox) -> Result<Self, PlatformError> {
        Self::start_at(ipc_socket_path(), mailbox)
    }

    pub(crate) fn start_at(
        socket_path: PathBuf,
        mailbox: EventMailbox,
    ) -> Result<Self, PlatformError> {
        if socket_path.exists() {
            let _ = fs::remove_file(&socket_path);
        }
        if let Some(parent) = socket_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let listener = UnixListener::bind(&socket_path)?;
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);

        let handle = std::thread::Builder::new()
            .name("justclock-unix-ipc".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(mut stream) = incoming else {
                        continue;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = Vec::with_capacity(4096);
                    if stream.read_to_end(&mut buf).is_ok()
                        && !buf.is_empty()
                        && let Ok(text) = String::from_utf8(buf)
                    {
                        if text == OPEN_SETTINGS_CONTROL {
                            mailbox.push(PlatformEvent::OpenSettings);
                        } else {
                            mailbox.push(PlatformEvent::IpcPayload(text));
                        }
                    }
                }
            })
            .map_err(PlatformError::Io)?;

        Ok(Self {
            socket_path,
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for UnixIpcServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Unblock `listener.incoming()` cleanly by opening & closing a local connection.
        let _ = UnixStream::connect(&self.socket_path);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let _ = fs::remove_file(&self.socket_path);
    }
}

/// Returns `1` when a running JustClock Unix IPC server answers on our socket, or `0` otherwise.
#[must_use]
pub fn find_running_overlay_hwnd() -> isize {
    let path = ipc_socket_path();
    if path.exists() && UnixStream::connect(&path).is_ok() {
        1
    } else {
        0
    }
}

/// Sends a UTF-8 JSON IPC payload to the running JustClock overlay over our Unix domain socket.
pub fn send_ipc_payload(_target_hwnd: isize, payload: &str) -> Result<(), PlatformError> {
    send_ipc_payload_to(&ipc_socket_path(), payload)
}

pub(crate) fn send_ipc_payload_to(
    path: &std::path::Path,
    payload: &str,
) -> Result<(), PlatformError> {
    let mut stream = UnixStream::connect(path)?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    stream.write_all(payload.as_bytes())?;
    stream.flush()?;
    Ok(())
}

/// Signals an already-running JustClock overlay process to open or focus its Settings window.
pub fn signal_existing_instance_open_settings() -> bool {
    send_ipc_payload_to(&ipc_socket_path(), OPEN_SETTINGS_CONTROL).is_ok()
}

/// Renders our crisp procedural monochrome Swiss clock icon as premultiplied RGBA `(w, h, bytes)`.
#[must_use]
pub(crate) fn render_tray_icon_rgba(size: u32) -> Option<Pixmap> {
    let mut pix = Pixmap::new(size, size)?;
    let s = size as f32;
    let cx = s * 0.5;
    let cy = s * 0.5;
    let r = s * 0.40;

    let mut white = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    white.set_color(Color::from_rgba8(244, 244, 246, 255));

    let ring_stroke = Stroke {
        width: (s * 0.085).max(1.5),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    if let Some(circle) = PathBuilder::from_circle(cx, cy, r) {
        pix.stroke_path(&circle, &white, &ring_stroke, Transform::identity(), None);
    }

    let mut hands = PathBuilder::new();
    hands.move_to(cx, cy);
    hands.line_to(cx - r * 0.36, cy - r * 0.24);
    hands.move_to(cx, cy);
    hands.line_to(cx + r * 0.48, cy - r * 0.34);
    if let Some(hp) = hands.finish() {
        let hand_stroke = Stroke {
            width: (s * 0.075).max(1.4),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pix.stroke_path(&hp, &white, &hand_stroke, Transform::identity(), None);
    }

    if let Some(dot) = PathBuilder::from_circle(cx, cy, (s * 0.065).max(1.2)) {
        pix.fill_path(&dot, &white, FillRule::Winding, Transform::identity(), None);
    }
    Some(pix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_guard_blocks_second_acquire_until_drop() {
        let path = std::env::temp_dir().join(format!(
            "justclock_test_lock_{}.lock",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);

        let first = SingleInstanceGuard::acquire_at(&path);
        assert!(first.is_ok(), "first acquire should succeed: {first:?}");

        let second = SingleInstanceGuard::acquire_at(&path);
        assert!(
            matches!(second, Err(PlatformError::AlreadyRunning)),
            "second acquire should return AlreadyRunning"
        );

        drop(first);
        let third = SingleInstanceGuard::acquire_at(&path);
        assert!(third.is_ok(), "acquire after drop should succeed");
        drop(third);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn unix_ipc_server_delivers_payload_and_open_settings_signal() {
        let sock = std::env::temp_dir().join(format!(
            "justclock_test_ipc_{}.sock",
            std::process::id()
        ));
        let _ = fs::remove_file(&sock);

        let mailbox = EventMailbox::new(None);
        let server = UnixIpcServer::start_at(sock.clone(), mailbox.clone());
        assert!(server.is_ok(), "IPC server must bind: {server:?}");

        assert!(send_ipc_payload_to(&sock, OPEN_SETTINGS_CONTROL).is_ok());
        assert!(send_ipc_payload_to(&sock, "{\"cmd\":\"reload_fonts\"}").is_ok());

        let mut received = Vec::new();
        for _ in 0..20 {
            received.extend(mailbox.wait_and_drain(Duration::from_millis(50)));
            if received.len() >= 2 {
                break;
            }
        }
        assert!(
            received
                .iter()
                .any(|e| matches!(e, PlatformEvent::OpenSettings)),
            "expected OpenSettings control event, got {received:?}"
        );
        assert!(
            received
                .iter()
                .any(|e| matches!(e, PlatformEvent::IpcPayload(s) if s == "{\"cmd\":\"reload_fonts\"}")),
            "expected JSON IPC payload, got {received:?}"
        );

        drop(server);
        assert!(!sock.exists(), "socket file should be removed on Drop");
    }

    #[test]
    fn tray_icon_renders_non_empty_pixels() {
        let pix = render_tray_icon_rgba(32);
        assert!(pix.is_some());
        if let Some(p) = pix {
            assert!(p.data().iter().skip(3).step_by(4).any(|&a| a > 200));
        }
    }
}
