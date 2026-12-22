//! OS-specific window selection and raw RGB delivery. The detector, timeline,
//! speech gates and all views are shared across the three desktop targets.
use crate::media;
use std::{future::Future, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[cfg(target_os = "linux")]
pub use call_notes_wayland::CaptureSource;
#[cfg(target_os = "linux")]
pub struct Capture(call_notes_wayland::Capture);

#[cfg(target_os = "linux")]
impl Capture {
    pub async fn available_sources() -> Result<Vec<CaptureSource>> {
        call_notes_wayland::Capture::available_sources().await
    }

    pub async fn start(source: CaptureSource) -> Result<Self> {
        Ok(Self(
            call_notes_wayland::Capture::start(source, None).await?,
        ))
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
        let native = media::tool("call-notes-pipewire-frames");
        let mut command = if native.is_absolute() {
            let mut native = media::command("call-notes-pipewire-frames");
            native.arg(node.to_string());
            native
        } else {
            let mut fallback = Command::new(media::tool("gst-launch-1.0"));
            fallback.args([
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
        // The portal-issued descriptor never goes through the shell. Only the
        // selected node can be read through this connection.
        unsafe {
            command.pre_exec(move || {
                if libc::dup2(fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        command
    }
}

#[cfg(not(target_os = "linux"))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CaptureSource;

#[cfg(not(target_os = "linux"))]
impl CaptureSource {
    pub fn label(self) -> &'static str {
        "Discord window"
    }
}

#[cfg(not(target_os = "linux"))]
pub struct Capture;

#[cfg(not(target_os = "linux"))]
impl Capture {
    pub async fn available_sources() -> Result<Vec<CaptureSource>> {
        Ok(vec![CaptureSource])
    }

    pub async fn start(_: CaptureSource) -> Result<Self> {
        let result = media::command("call-notes-media").arg("check").output()?;
        if !result.status.success() {
            return Err(std::io::Error::other(
                String::from_utf8_lossy(&result.stderr).trim().to_string(),
            )
            .into());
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
        let mut command = media::command("call-notes-media");
        command
            .arg("frames")
            .arg(width.to_string())
            .arg(height.to_string());
        command
    }
}
