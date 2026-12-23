//! OS-specific window selection and raw RGB delivery. The detector, timeline,
//! speech gates and all views are shared across the three desktop targets.
#[cfg(target_os = "macos")]
pub use crate::mac_capture::{Capture, CaptureSource};
#[cfg(not(target_os = "macos"))]
use crate::media;
#[cfg(not(target_os = "macos"))]
use std::{future::Future, process::Command};
#[cfg(not(target_os = "macos"))]
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[cfg(target_os = "linux")]
pub use quill_wayland::CaptureSource;
#[cfg(target_os = "linux")]
pub struct Capture(quill_wayland::Capture);

#[cfg(target_os = "linux")]
impl Capture {
    pub async fn available_sources() -> Result<Vec<CaptureSource>> {
        quill_wayland::Capture::available_sources().await
    }

    pub async fn start(source: CaptureSource) -> Result<Self> {
        Ok(Self(quill_wayland::Capture::start(source, None).await?))
    }

    pub async fn hold_until_closed(
        self,
        stop: impl Future<Output = ()>,
        ready: impl FnOnce(),
    ) -> Result<()> {
        self.0.hold_until_closed(stop, ready).await
    }

    pub fn frames(&self, width: usize, height: usize) -> Command {
        use std::{
            io,
            os::{fd::AsRawFd, unix::process::CommandExt},
        };
        let node = self.0.stream.pipe_wire_node_id();
        let native = media::tool("quill-pipewire-frames");
        let mut command = if native.is_absolute() {
            let mut native = media::command("quill-pipewire-frames");
            let _ = native.arg(node.to_string());
            native
        } else {
            let mut fallback = Command::new(media::tool("gst-launch-1.0"));
            let _ = fallback.args([
                "-q",
                "pipewiresrc",
                "fd=3",
                &format!("path={node}"),
                "!",
                "videoconvert",
                "!",
                "videoscale",
                "add-borders=true",
                "!",
                "videorate",
                "drop-only=true",
                "!",
                &format!("video/x-raw,format=RGB,width={width},height={height},framerate=5/1"),
                "!",
                "fdsink",
                "fd=1",
                "sync=false",
            ]);
            fallback
        };
        let fd = self.0.remote.as_raw_fd();
        #[expect(unsafe_code)]
        // SAFETY: The monitor spawns the child while the portal owns fd.
        // Between fork and exec only use async-signal-safe descriptor calls
        // and capture errno on failure. Descriptor 3 is the helper's input.
        unsafe {
            let _ = command.pre_exec(move || {
                if libc::dup2(fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        command
    }
}

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CaptureSource;

#[cfg(windows)]
impl CaptureSource {
    pub fn label(self) -> &'static str {
        crate::i18n::tr("Discord window")
    }
}

#[cfg(windows)]
pub struct Capture;

#[cfg(windows)]
impl Capture {
    pub async fn available_sources() -> Result<Vec<CaptureSource>> {
        Ok(vec![CaptureSource])
    }

    pub async fn start(_: CaptureSource) -> Result<Self> {
        let result = media::command("power-word-quill-media")
            .arg("check")
            .output()?;
        if !result.status.success() {
            let detail = String::from_utf8_lossy(&result.stderr);
            let message = if detail.trim().is_empty() {
                crate::i18n::tr_format!(
                    "Discord window capture could not start ({}).",
                    [],
                    result.status
                )
            } else {
                detail.trim().to_owned()
            };
            return Err(std::io::Error::other(message).into());
        }
        Ok(Self)
    }

    pub async fn hold_until_closed(
        self,
        stop: impl Future<Output = ()>,
        ready: impl FnOnce(),
    ) -> Result<()> {
        ready();
        stop.await;
        Ok(())
    }

    pub fn frames(&self, width: usize, height: usize) -> Command {
        let mut command = media::command("power-word-quill-media");
        let _ = command
            .arg("frames")
            .arg(width.to_string())
            .arg(height.to_string());
        command
    }
}
