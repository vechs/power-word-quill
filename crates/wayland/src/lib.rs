//! Wayland ScreenCast portal sessions for Power Word Quill.

use std::{error::Error, future::Future, io, os::fd::OwnedFd};

use ashpd::{
    WindowIdentifier,
    desktop::{
        Session,
        screencast::{Screencast, SelectSourcesOptions, SourceType, Stream},
    },
};
use futures_lite::StreamExt;

type PortalResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Source type offered by the desktop portal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureSource {
    /// Share a single Discord window.
    DiscordWindow,
    /// Share a display containing the visible Discord roster.
    Display,
}

impl CaptureSource {
    fn portal_type(self) -> SourceType {
        match self {
            Self::DiscordWindow => SourceType::Window,
            Self::Display => SourceType::Monitor,
        }
    }

    /// Return the picker label for this source.
    pub const fn label(self) -> &'static str {
        match self {
            Self::DiscordWindow => "Discord window",
            Self::Display => "Display",
        }
    }
}

/// The PipeWire connection and permission stay tied to the portal session.
pub struct Capture {
    session: Session<Screencast>,
    /// Stream selected in the compositor picker.
    pub stream: Stream,
    /// PipeWire remote authorized by the portal session.
    pub remote: OwnedFd,
}

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capture")
            .field("node", &self.stream.pipe_wire_node_id())
            .finish_non_exhaustive()
    }
}

impl Capture {
    /// Query the source types supported by the compositor.
    ///
    /// # Errors
    /// Fails if the desktop portal is unavailable or cannot report its source types.
    pub async fn available_sources() -> PortalResult<Vec<CaptureSource>> {
        let types = Screencast::new().await?.available_source_types().await?;
        Ok([CaptureSource::DiscordWindow, CaptureSource::Display]
            .into_iter()
            .filter(|source| types.contains(source.portal_type()))
            .collect())
    }

    /// Open the compositor's consent picker for one source of the requested kind.
    ///
    /// # Errors
    /// Fails on cancellation, unsupported source types, an unexpected stream selection or
    /// failure to open the PipeWire remote.
    pub async fn start(
        source: CaptureSource,
        parent: Option<&WindowIdentifier>,
    ) -> PortalResult<Self> {
        let portal = Screencast::new().await?;
        let source_type = source.portal_type();
        let requested = portal.available_source_types().await? & source_type;
        if requested.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "{} sharing is unavailable in this compositor.",
                    source.label()
                ),
            )
            .into());
        }

        let session = portal.create_session(Default::default()).await?;
        let result = async {
            let options = SelectSourcesOptions::default()
                .set_sources(requested)
                .set_multiple(false);
            portal.select_sources(&session, options).await?.response()?;
            let response = portal
                .start(&session, parent, Default::default())
                .await?
                .response()?;
            let [stream] = response.streams() else {
                return Err(io::Error::other("The portal did not supply one video stream.").into());
            };
            if stream
                .source_type()
                .is_some_and(|selected| selected != source_type)
            {
                return Err(
                    io::Error::other("The portal returned a different kind of source.").into(),
                );
            }
            let remote = portal
                .open_pipe_wire_remote(&session, Default::default())
                .await?;
            Ok((stream.clone(), remote))
        }
        .await;

        match result {
            Ok((stream, remote)) => Ok(Self {
                session,
                stream,
                remote,
            }),
            Err(error) => {
                let _ = session.close().await;
                Err(error)
            }
        }
    }

    /// Release the portal session and its capture permission.
    ///
    /// # Errors
    /// Returns a portal error if the close request fails.
    pub async fn close(self) -> PortalResult<()> {
        self.session.close().await?;
        Ok(())
    }

    /// Keep the source open until Power Word Quill stops it or the compositor revokes it.
    ///
    /// # Errors
    /// Returns an error if subscribing to closure notifications or closing the session
    /// fails. Compositor revocation is a normal exit.
    pub async fn hold_until_closed(
        self,
        stop: impl Future<Output = ()>,
        ready: impl FnOnce(),
    ) -> PortalResult<()> {
        let revoked = async {
            let mut closed = self.session.receive_closed().await?;
            ready();
            closed.next().await;
            Ok::<(), ashpd::Error>(())
        };
        match tokio::select! { _ = stop => None, result = revoked => Some(result) } {
            None => self.close().await,
            Some(Ok(())) => Ok(()),
            Some(Err(error)) => {
                let _ = self.close().await;
                Err(error.into())
            }
        }
    }
}
