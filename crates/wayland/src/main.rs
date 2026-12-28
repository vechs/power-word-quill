//! Command-line probe for Wayland capture sources.
#![allow(
    unused_crate_dependencies,
    reason = "The probe calls the library, which owns the portal and stream dependencies"
)]

use quill_wayland::{Capture, CaptureSource};
use std::{error::Error, io};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut arguments = std::env::args().skip(1);
    let mode = match (arguments.next().as_deref(), arguments.next()) {
        (None | Some("--list"), None) => None,
        (Some("--window"), None) => Some(CaptureSource::DiscordWindow),
        (Some("--display"), None) => Some(CaptureSource::Display),
        _ => {
            return Err(
                io::Error::other("Usage: quill-wayland [--list | --window | --display]").into(),
            );
        }
    };
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        return Err(io::Error::other("Run this probe inside a Wayland desktop session.").into());
    }

    if let Some(source) = mode {
        match source {
            CaptureSource::DiscordWindow => {
                println!("Choose the Discord window in the system picker.")
            }
            CaptureSource::Display => {
                println!("Choose the display showing the Discord voice roster.")
            }
        }
        let capture = Capture::start(source, None).await?;
        println!(
            "Portal opened PipeWire video node {}.",
            capture.stream.pipe_wire_node_id()
        );
        capture.close().await?;
    } else {
        let sources = Capture::available_sources().await?;
        if sources.is_empty() {
            println!("The compositor offers neither window nor display sharing.");
        }
        for source in sources {
            println!("{}", source.label());
        }
    }
    Ok(())
}
