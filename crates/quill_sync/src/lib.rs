//! Versioned, read-only PWQ device sync. The transport knows neither the desktop
//! archive layout nor the UI. A standalone host can implement [Library].
use serde::{Deserialize, Serialize};
use std::{io, sync::Arc};
#[cfg(feature = "server-client")]
pub mod compatibility;
pub mod knowledge;
pub mod replication;

/// SHA-256 as lowercase hex for opaque revisions and certificate identifiers.
pub fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in ring::digest::digest(&ring::digest::SHA256, bytes).as_ref() {
        write!(out, "{byte:02x}").expect("write to String");
    }
    out
}

/// A shared desktop catalog. IDs are opaque, never filesystem paths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    /// Stable campaign ID.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Visible sessions, in display order.
    pub sessions: Vec<Session>,
    /// Titles only. No local file paths or reference content.
    pub references: Vec<Reference>,
}

/// One visible session.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Containing campaign display name.
    pub campaign: String,
    /// Stable campaign identifier.
    pub campaign_id: String,
    /// Stable session ID.
    pub id: String,
    /// Display title.
    pub name: String,
    /// Whether capture is active.
    pub live: bool,
    /// Opaque revision of published contents.
    pub revision: String,
}

/// Current transcript content, with no earlier revisions, files or credentials.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Stable entry ID.
    pub id: String,
    /// Display timestamp on the host.
    pub time: String,
    /// Speaker label.
    pub speaker: String,
    /// Server Find source, when supplied. True for microphone, false for speaker.
    /// Never sent over Local Sync or written to the offline transcript cache.
    #[serde(skip)]
    pub microphone: Option<bool>,
    /// Character, if assigned.
    pub actor: Option<String>,
    /// Published words.
    pub text: String,
    /// Classification.
    pub tag: String,
    /// Highlight notes or excerpts.
    pub notes: Vec<Note>,
}

/// A sticky note anchored to a transcript line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Highlight identifier.
    pub id: String,
    /// Note or highlighted passage.
    pub text: String,
    /// Desktop swatch number, or zero for the theme default.
    pub colour: u8,
}

/// A reference collection in the shared campaign.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    /// Containing campaign display name.
    pub campaign: String,
    /// Stable campaign identifier.
    pub campaign_id: String,
    /// Display name.
    pub name: String,
    /// Enabled on the desktop.
    pub active: bool,
    /// Article titles.
    pub articles: Vec<String>,
}

/// A shared collection of campaigns on a desktop or server.
pub trait Library: Send + Sync + 'static {
    /// Return visible session metadata.
    /// # Errors
    /// Returns an error if the campaign cannot be safely read.
    fn catalog(&self) -> io::Result<Catalog>;
    /// Read one visible session in timeline order.
    /// # Errors
    /// Returns an error for unknown, removed or inaccessible sessions.
    fn transcript(&self, session: &str) -> io::Result<Arc<Vec<Line>>>;
}

/// A requesting or paired reader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// SHA-256 fingerprint of the device certificate.
    pub id: String,
    /// Label supplied by the reader, for display only.
    pub name: String,
}

/// Current state of the reader's connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    /// Reading saved data.
    #[default]
    Offline,
    /// Attempting a connection.
    Connecting,
    /// Waiting for desktop confirmation.
    AwaitingApproval,
    /// Authenticated, receiving updates.
    Connected,
    /// Invalid, rejected or expired invitation.
    PairingFailed,
    /// The account server explicitly advertises an incompatible API.
    Incompatible,
    /// Local changes could not be safely stored.
    StorageError,
}

/// A server workspace returned to an authenticated reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// Opaque workspace ID.
    pub id: String,
    /// Workspace display name.
    pub name: String,
    /// Access level on this server.
    pub role: String,
    /// Server account identifier. Older stored logins refresh this on reconnect.
    #[serde(default)]
    pub user_id: String,
    /// Display name of the signed-in member, when supplied by the server.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Fallback for profiles with no public name and no prior login metadata.
    #[serde(default)]
    pub username: String,
}

/// Snapshot for a read-only companion UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientState {
    #[cfg(feature = "server-client")]
    /// Encrypted per-account connection preferences, without server credentials.
    pub offline: client::remote::offline::Offline,
    /// Account scope for device-only data, including origin, user and workspace.
    /// Empty without a verified server identity.
    #[cfg(feature = "server-client")]
    pub account_id: String,
    /// Volatile campaign publications, never part of the offline transcript cache.
    #[cfg(feature = "server-client")]
    pub shared: Arc<SharedMaterials>,
    /// Online campaign owner and GM navigation hints only. Never cached or used to grant access.
    #[cfg(feature = "server-client")]
    pub gm_campaigns: Arc<std::collections::HashSet<String>>,
    /// Live limits for the selected server session. Never part of Local Sync.
    #[cfg(feature = "server-client")]
    pub access: Option<SessionAccess>,
    /// Volatile edit eligibility from the online server snapshot only.
    #[cfg(feature = "server-client")]
    pub edits: Option<Arc<TranscriptEdits>>,
    /// Outcome of the last explicit desktop sign-in approval.
    pub approved_desktop: Option<bool>,
    /// Server workspaces available during sign-in or a foreground workspace selection.
    pub workspaces: Vec<Workspace>,
    /// Chosen server workspace. Local Sync keeps this empty.
    pub workspace: Option<Workspace>,
    /// Network state.
    pub status: Status,
    /// Credentials are stored locally.
    pub paired: bool,
    /// Stable identifier of this desktop for scoping phone-only journals.
    pub desktop_id: String,
    /// Short device fingerprint for visual confirmation.
    pub fingerprint: String,
    /// Most recently received session list.
    pub catalog: Option<Catalog>,
    /// Selected session, if any.
    pub session: Option<String>,
    /// Current lines of that session.
    pub lines: Arc<Vec<Line>>,
    /// Untrusted service addresses found on the local network.
    pub nearby: Vec<String>,
    /// Local copies available to open offline.
    pub cached: Vec<String>,
    /// Waiting for the selected session.
    pub loading: bool,
}

mod cache;
mod client;
#[cfg(feature = "server-client")]
pub mod intelligence;
#[cfg(feature = "server-client")]
pub mod signin;
mod wire;
pub use client::Client;
#[cfg(feature = "server-client")]
pub use client::remote::audio::Recordings;
#[cfg(feature = "server-client")]
pub use client::remote::edits::{
    Correction, CorrectionField, CorrectionOutcome, SessionAccess, TranscriptEdits,
};
#[cfg(feature = "server-client")]
pub use client::remote::foreground::ForegroundReader;
#[cfg(feature = "server-client")]
pub use client::remote::materials::{
    Discussion, DiscussionAlert, MaterialCitation, MaterialImage, REACTIONS, SecretChange,
    SharedComment, SharedMaterial, SharedMaterials, SharedMember, SharedReaction,
    material_protocol, peer,
};
#[cfg(feature = "server-client")]
pub use client::remote::preferences::AccountPreferences;
#[cfg(feature = "server-client")]
pub use client::remote::roster::CharacterLevel;
#[cfg(feature = "server-client")]
pub use client::remote::wizard::{CampaignVtt, WizardSession};
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host")]
pub use host::{Host, revoke_device, trust_devices};

#[cfg(feature = "server-client")]
pub use cache::JournalStore;
