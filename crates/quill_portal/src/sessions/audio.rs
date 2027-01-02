//! Playback is tied to an upload and a recording offset, never a wall time.
use super::*;
use quill_design::Glyph;

pub(super) struct Transport {
    pub(super) manage: bool,
    // Follow the current viewport until the listener explicitly chooses a layout.
    expanded: Option<bool>,
    failed_upload: Option<String>,
    upload_percent: Option<u8>,
    volume: u8,
    restore: u8,
    speed: u16,
    trimming: bool,
    start: Option<f64>,
    end: Option<f64>,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            manage: false,
            expanded: None,
            failed_upload: None,
            upload_percent: None,
            volume: 100,
            restore: 100,
            speed: 100,
            trimming: false,
            start: None,
            end: None,
        }
    }
}
const SPEEDS: &[u16] = &[50, 75, 100, 125, 150, 175, 200];

fn clock(seconds: f64) -> String {
    let n = seconds as u64;
    format!("{}:{:02}", n / 60, n % 60)
}
pub(super) fn track_key(track: &str) -> bool {
    (1..=80).contains(&track.len())
        && track
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
impl App {
    fn active_track(&self) -> Option<&Value> {
        let upload = self.sessions.audio["upload"].as_str()?;
        rows(&self.sessions.tracks)
            .iter()
            .find(|t| t["upload_id"] == upload)
    }

    /// A selection belongs to a specific authorised upload. Round both points
    /// once to worker milliseconds and reject a collapsed or invalid interval.
    pub(super) fn marked_clip(&self) -> Option<(&Value, u32, u32)> {
        if !self.can_hear_session() || !self.can_copy_session() {
            return None;
        }
        let transport = &self.sessions.transport;
        let (a, b) = (transport.start?, transport.end?);
        let total = self.sessions.audio["total"].as_f64()?;
        if !total.is_finite() || !(0.0..=total).contains(&a) || !(a..=total).contains(&b) {
            return None;
        }
        let (start, end) = super::jobs::milliseconds(a, b)?;
        let track = self.active_track()?;
        if !track_key(s(track, "track")) || s(track, "upload_id").is_empty() {
            return None;
        }
        Some((track, start, end))
    }

    fn wav_clip(&self) -> Option<Value> {
        let (track, start, end) = self.marked_clip()?;
        if track["content_type"] != "audio/wav" || track["size"].as_u64()? <= 44 {
            return None;
        }
        Some(
            json!({"kind":"s:clip","upload":track["upload_id"],"size":track["size"],
            "path":format!("{}/audio/{}",self.session_path(),s(track,"track")),
            "start": start, "end":end}),
        )
    }

    pub(crate) fn playback_volume(&self) -> u8 {
        self.sessions.transport.volume
    }

    // Return a cheap update only when the transport controls are unchanged.
    // Always apply progress through the normal upload and grant checks first.
    pub(crate) fn playback_motion(&mut self, value: &str) -> Option<(f64, String)> {
        let before = &self.sessions.audio;
        let paused = before["paused"].as_bool();
        let buffering = before["buffering"] == true;
        let duration = before["total"].as_f64();
        self.audio_action("progress", "", value);
        let audio = &self.sessions.audio;
        if !self.can_hear_session()
            || self.active_track().is_none()
            || buffering != (audio["buffering"] == true)
            || paused != audio["paused"].as_bool()
            || duration != audio["total"].as_f64()
        {
            return None;
        }
        let at = audio["at"].as_f64()?;
        Some((at, clock(at)))
    }

    pub(super) fn audio_management(&self) -> bool {
        self.can_hear_session()
            && (self.tab == "Audio" || self.tab == "Transcript" && self.sessions.transport.manage)
    }

    // Show the bar on metadata alone. No recording is opened or decoded
    // until a listener explicitly requests a track or a transcript cue.
    fn preferred_track(&self) -> Option<usize> {
        let tracks = rows(&self.sessions.tracks);
        tracks
            .iter()
            .position(|t| t["track"] == "mixed")
            .or_else(|| (!tracks.is_empty()).then_some(0))
    }

    // Both the transport and the track list must agree before playback starts.
    // Only an actual grant can make a track active for playback and seeking.
    fn selected_track(&self) -> Option<&Value> {
        self.active_track()
            .or_else(|| rows(&self.sessions.tracks).get(self.preferred_track()?))
    }

    fn player_expanded(&self) -> bool {
        self.sessions.transport.expanded.unwrap_or(!self.compact)
    }

    pub(super) fn player_view(&self) -> Node {
        let audio = &self.sessions.audio;
        let tracks = rows(&self.sessions.tracks);
        let active = self.active_track();
        let at = audio["at"].as_f64().unwrap_or(0.);
        let duration = audio["total"].as_f64().unwrap_or(0.).max(0.);
        let mut seek = field("range", "playback", at.to_string())
            .class("pwq-seek")
            .hint(self.message("Playback position"))
            .action("s:seek")
            .disabled(duration <= 0.);
        seek.min = "0".into();
        seek.max = duration.to_string();
        seek.step = "0.1".into();
        let prefs = accounts::preferences::decode(&self.profile);
        let transport = &self.sessions.transport;
        let paused = active.is_none() || audio["paused"] == true;
        let mut volume = field("range", "playback-volume", transport.volume.to_string())
            .class("audio-volume")
            .hint(self.message("Volume"))
            .action("s:volume");
        volume.min = "0".into();
        volume.max = "100".into();
        volume.step = "1".into();
        let name = self.selected_track().map_or("", |t| s(t, "track"));
        let expanded = self.player_expanded();
        let current = if expanded && tracks.len() > 1 {
            select(
                "playback-track",
                name,
                tracks
                    .iter()
                    .map(|t| {
                        let key = s(t, "track");
                        (key.to_owned(), key.to_owned())
                    })
                    .collect(),
            )
            .hint(self.message("Recording"))
            .action("s:choose-track")
        } else {
            text("strong", name)
        };
        let pending = self.sessions.listen.is_object();
        let (playback, icon) = if pending {
            (self.message("Cancel"), Glyph::Close)
        } else if paused {
            (self.message("Play"), Glyph::Play)
        } else {
            (self.message("Pause"), Glyph::Pause)
        };
        let failed = transport
            .failed_upload
            .as_deref()
            .is_some_and(|id| self.selected_track().is_some_and(|t| t["upload_id"] == id));
        let status = quill_design::transcript::playback_status(
            failed,
            pending,
            active.is_some(),
            audio["buffering"] == true && !paused,
            duration > 0.,
        );
        let mut controls = vec![
            button(playback, "s:toggle")
                .glyph(icon.path())
                .hint(format!("{playback} {name}"))
                .class("tool-icon audio-toggle"),
            current,
            if let Some(message) = status {
                caption("small", message).class("audio-state")
            } else {
                text("small", clock(at)).class("audio-elapsed")
            },
            seek,
            text(
                "small",
                if status.is_none() {
                    clock(duration)
                } else {
                    String::new()
                },
            ),
            select(
                "playback-speed",
                &transport.speed.to_string(),
                SPEEDS
                    .iter()
                    .map(|v| (v.to_string(), format!("{}×", f64::from(*v) / 100.)))
                    .collect(),
            )
            .class("audio-speed")
            .hint(self.message("Playback speed"))
            .action("s:rate"),
        ];
        let mut settings = vec![
            if transport.volume == 0 {
                command("Unmute", "s:mute").glyph(Glyph::Muted.path())
            } else {
                command("Mute", "s:mute").glyph(Glyph::Volume.path())
            }
            .class("tool-icon"),
            volume,
            text("small", format!("{}%", transport.volume)).class("audio-volume-label"),
        ];
        if active.is_some() {
            settings.extend([
                button(format!("−{} s", prefs.backward), "s:back").hint(self.message("Skip back")),
                button(format!("+{} s", prefs.forward), "s:forward")
                    .hint(self.message("Skip forward")),
                command("Restart", "s:restart")
                    .glyph(Glyph::Refresh.path())
                    .class("tool-icon")
                    .hint("Restart"),
            ]);
            if self.tab == "Transcript" && expanded {
                controls.push(
                    command("Jump to playback position", "s:playing-line")
                        .glyph(Glyph::Jump.path())
                        .hint("Jump to playback position")
                        .class("tool-icon"),
                );
            }
        }
        controls.push(
            named_tool(
                quill_design::tools::Tool::PlayerDetails { expanded },
                "s:player-details",
            )
            .class("tool-icon disclosure audio-details")
            .checked(expanded),
        );
        let mut sections = vec![group("row audio-controls", controls)];
        if expanded {
            sections.push(group("row audio-settings", settings));
        }
        let peaks = self
            .selected_track()
            .map(|t| s(t, "peaks"))
            .filter(|p| p.len() == 2048 && p.bytes().all(|b| b.is_ascii_hexdigit()));
        let detail = self.compact
            && active.is_some_and(|t| {
                t["content_type"] == "audio/wav" && t["size"].as_u64().is_some_and(|n| n > 44)
            })
            && duration > 0.
            && (peaks.is_none()
                || duration > f64::from(quill_design::transcript::PHONE_WAVE_SECONDS));
        let mut wave = match peaks {
            Some(data) => node("span").class("audio-wave audio-overview").value(data),
            None => node("span").class("audio-wave"),
        };
        if detail {
            wave.class.push_str(" audio-detail");
        }
        if (detail || peaks.is_some()) && active.is_some() && duration > 0. {
            let percent = |pos: f64| (100. * (pos / duration).clamp(0., 1.)).to_string();
            if let Some(start) = transport.start {
                let mut selection = node("span").class("audio-marked");
                selection.min = percent(start);
                selection.max = percent(transport.end.unwrap_or(start));
                wave.children.push(selection);
            }
            wave.children
                .push(node("span").class("audio-playhead").value(percent(at)));
        }
        sections.push(wave);
        if expanded && active.is_some() && duration > 0. {
            let start = transport.start;
            let end = transport.end;
            let stamp = |pos: f64| format!("{}.{}", clock(pos), (pos * 10.) as u64 % 10);
            let start_label = self.message("Set selection start");
            let end_label = self.message("Set selection end");
            let marker = |hint: &str, at: Option<f64>, glyph: Glyph, action, class| {
                let value = at.map(stamp);
                let accessible = value
                    .as_ref()
                    .map_or_else(|| hint.to_owned(), |time| format!("{hint} · {time}"));
                button(value.unwrap_or_else(|| hint.to_owned()), action)
                    .class(class)
                    .glyph(glyph.path())
                    .hint(accessible)
            };
            let mut range = vec![
                marker(start_label, start, Glyph::ClipStart, "s:mark-in", "mark-in"),
                marker(end_label, end, Glyph::ClipEnd, "s:mark-out", "mark-out")
                    .disabled(start.is_none()),
            ];
            if let (Some(a), Some(b)) = (start, end) {
                range.push(
                    button(self.message("Play selection"), "s:play-range")
                        .glyph(Glyph::Play.path())
                        .class("play-range")
                        .hint(self.message("Play selection")),
                );
                range.push(text("small", stamp(b - a)));
                range.push(
                    tool_icon("Adjust selection", "s:trim", Glyph::Edit)
                        .class("tool-icon trim-selection")
                        .checked(transport.trimming)
                        .hint(self.message("Adjust selection")),
                );
                if self.wav_clip().is_some() {
                    range.push(
                        tool_icon("Export selection", "s:clip", Glyph::Export)
                            .hint(self.message("Export selection")),
                    );
                }
                if self.worker_access() && self.marked_clip().is_some() {
                    range.push(
                        tool_icon("Submit a job", "s:job-selection", Glyph::Checklist)
                            .hint(self.message("Submit a job")),
                    );
                }
            }
            if start.is_some() {
                range.push(
                    command("Clear", "s:clear-range")
                        .glyph(Glyph::Close.path())
                        .class("tool-icon clear-range")
                        .hint(self.message("Clear")),
                );
            }
            sections.push(group("row audio-range", range));
            if start.is_some() && end.is_some() {
                let hint = if !self.can_copy_session() {
                    "You can listen here. Exporting a selection requires copy access."
                } else if self.wav_clip().is_none() {
                    "Select a passage on a PCM WAV track to export audio."
                } else {
                    "Export selection · PCM WAV, up to 16 MiB of audio."
                };
                sections.push(caption("small", hint).class("audio-range"));
            }
            if transport.trimming
                && let (Some(a), Some(b)) = (start, end)
            {
                let mut fine = vec![];
                for (edge, glyph, description) in [
                    ("a-", Glyph::ClipStart, start_label),
                    ("a+", Glyph::ClipStart, start_label),
                    ("b-", Glyph::ClipEnd, end_label),
                    ("b+", Glyph::ClipEnd, end_label),
                ] {
                    let direction = if edge.ends_with('+') { "+" } else { "−" };
                    fine.push(
                        button(direction, format!("s:nudge:{edge}"))
                            .glyph(glyph.path())
                            .hint(format!("{description} {direction}0.1 s"))
                            .disabled(
                                quill_design::transcript::nudge_clip(a, b, duration, edge)
                                    .is_none(),
                            ),
                    );
                }
                fine.push(text("small", "± 0.1 s"));
                sections.push(group("row audio-range trim-edges", fine));
            }
        }
        group(
            if expanded {
                "audio-player"
            } else {
                "audio-player player-compact"
            },
            sections,
        )
    }

    fn jump_to_audio(&mut self) {
        if self.tab != "Transcript" || self.active_track().is_none() {
            return;
        }
        let Some(at) = self.sessions.audio["at"].as_f64() else {
            return;
        };
        let ms = (at * 1000.) as u64;
        let lines = arr(&self.transcript, "lines");
        if let Some(line) = lines
            .iter()
            .filter_map(|v| Some((v["recording_offset_ms"].as_u64()?, v)))
            .filter(|(offset, _)| *offset <= ms)
            .max_by_key(|(offset, _)| *offset)
            .map(|(_, line)| line)
        {
            self.sessions.jump = s(line, "id").to_owned();
        }
    }

    pub(super) fn audio_view(&self) -> Node {
        if !self.can_hear_session() {
            return caption("p", "Audio unavailable.");
        }
        let mut page = vec![];
        if self.can_edit_session() {
            page.push(self.mic_view());
            let name = self.get("track-name").trim();
            let replacing = rows(&self.sessions.tracks)
                .iter()
                .any(|v| v["track"] == name);
            let progress = self.sessions.transport.upload_percent;
            let mut controls = vec![
                field("textinput", "track-name", name)
                    .hint("Track name, e.g. microphone")
                    .disabled(progress.is_some()),
                command(
                    if replacing {
                        "Choose replacement…"
                    } else {
                        "Choose audio and upload…"
                    },
                    "s:upload",
                )
                .class("primary")
                .disabled(progress.is_some()),
            ];
            if let Some(percent) = progress {
                controls.push(text(
                    "strong",
                    self.message_with("Uploading · {}%", &[&percent]),
                ));
            }
            page.push(group(
                "card",
                vec![
                    caption("h2", "Share a recording with this campaign"),
                    row(controls),
                ],
            ));
        }
        if self.tab == "Audio" && !rows(&self.sessions.tracks).is_empty() {
            page.push(self.player_view());
        }
        let selected = self.selected_track();
        for (i, t) in rows(&self.sessions.tracks).iter().enumerate() {
            let mb = t["size"].as_f64().unwrap_or_default() / 1048576.;
            let name = s(t, "track");
            let current =
                selected.is_some_and(|v| v["track"] == name && v["upload_id"] == t["upload_id"]);
            page.push(group(
                if current {
                    "row audio-track selected-track"
                } else {
                    "row audio-track"
                },
                vec![
                    text("strong", name),
                    text("small", format!("{mb:.1} MiB")),
                    if current {
                        caption("small", "Selected")
                            .class("track-state")
                            .glyph(Glyph::Check.path())
                    } else {
                        command("Play", format!("s:play:{i}"))
                            .hint(format!("{} {name}", self.message("Play")))
                            .class("cue")
                    },
                ],
            ));
        }
        if rows(&self.sessions.tracks).is_empty() {
            page.push(caption("p", "No recordings available."));
        }
        group("session audio-tracks", page)
    }
    pub(super) fn audio_action(&mut self, cmd: &str, arg: &str, value: &str) {
        if !self.can_hear_session() {
            return;
        }
        match cmd {
            "audio" if self.tab == "Transcript" && !self.sessions.room.watching => {
                self.sessions.transport.manage = !self.sessions.transport.manage;
                if self.sessions.transport.manage {
                    self.session_get("s:tracks", "/audio");
                }
            }
            "player-details" if self.selected_track().is_some() => {
                self.sessions.transport.expanded = Some(!self.player_expanded());
            }
            "choose-track" => {
                if let Some(index) = rows(&self.sessions.tracks)
                    .iter()
                    .position(|t| t["track"] == value)
                {
                    self.start_play(index, 0);
                }
            }
            "playing-line" => self.jump_to_audio(),
            "clip" => {
                if let Some(effect) = self.wav_clip() {
                    self.effect(effect);
                }
            }
            "clip-error" if self.wav_clip().is_some() => {
                self.notice = self.message("Cannot export this selection. Check access and select a shorter PCM WAV passage.").into();
            }
            "mark-in" | "mark-out" | "clear-range" | "play-range" | "trim" | "nudge"
                if self.active_track().is_some() =>
            {
                let Some(total) = self.sessions.audio["total"].as_f64().filter(|v| *v > 0.) else {
                    return;
                };
                let Some(at) = self.sessions.audio["at"]
                    .as_f64()
                    .filter(|v| (0.0..=total).contains(v))
                else {
                    return;
                };
                let t = &mut self.sessions.transport;
                match cmd {
                    "trim" if t.start.is_some() && t.end.is_some() => {
                        t.trimming = !t.trimming;
                        return;
                    }
                    "nudge" if t.trimming => {
                        let (Some(a), Some(b)) = (t.start, t.end) else {
                            return;
                        };
                        let Some((a, b)) = quill_design::transcript::nudge_clip(a, b, total, arg)
                        else {
                            return;
                        };
                        t.start = Some(a);
                        t.end = Some(b);
                    }
                    "mark-in" if at < total => {
                        t.trimming = false;
                        t.start = Some(at);
                        t.end = None;
                    }
                    "mark-out" if t.start.is_some_and(|a| at > a) => t.end = Some(at),
                    "mark-out" => {
                        self.notice = self.message("Choose an end after the start.").into()
                    }
                    "clear-range" => {
                        t.trimming = false;
                        t.start = None;
                        t.end = None;
                    }
                    "play-range" => {
                        if let (Some(a), Some(b)) = (t.start, t.end)
                            && b > a
                            && b <= total
                        {
                            self.effect(json!({"kind":"s:play-range","at":a,"end":b}));
                        }
                        return;
                    }
                    _ => return,
                }
                self.effect(json!({"kind":"s:clear-range"}));
            }
            "mute" => {
                let t = &mut self.sessions.transport;
                if t.volume == 0 {
                    t.volume = t.restore;
                } else {
                    t.restore = t.volume;
                    t.volume = 0;
                }
                let value = t.volume;
                self.effect(json!({"kind":"s:volume","value":value}));
            }
            "volume" => {
                if let Ok(volume @ 0..=100) = value.parse::<u8>() {
                    self.sessions.transport.volume = volume;
                    self.effect(json!({"kind":"s:volume","value":volume}));
                }
            }
            "rate" => {
                if let Ok(rate) = value.parse::<u16>()
                    && SPEEDS.contains(&rate)
                {
                    self.sessions.transport.speed = rate;
                    self.effect(json!({"kind":"s:rate","value":rate}));
                }
            }
            "toggle" if self.sessions.listen.is_object() => {
                // A pending listen request is only a grant check. Dropping its
                // tag prevents a later reply from starting or replacing audio.
                self.sessions.listen = Value::Null;
            }
            "toggle" if self.active_track().is_none() => {
                if let Some(index) = self.preferred_track() {
                    self.start_play(index, 0);
                }
            }
            "upload" | "replace"
                if self.can_edit_session()
                    && self.audio_management()
                    && self.sessions.transport.upload_percent.is_none() =>
            {
                let name = self.get("track-name").trim().to_owned();
                if !track_key(&name) {
                    self.notice =
                        "Use 1–80 letters, digits, underscores or hyphens for this track.".into();
                    return;
                }
                let previous = rows(&self.sessions.tracks)
                    .iter()
                    .find(|v| v["track"] == name)
                    .map(|v| s(v, "upload_id").to_string());
                if cmd == "upload"
                    && let Some(prev) = previous
                {
                    self.open_session("s:replace");
                    self.set("track-name", name);
                    self.set("previous", prev);
                    return;
                }
                if cmd == "replace"
                    && (self.modal != "s:replace"
                        || previous.as_deref() != Some(self.get("previous"))
                        || !self.session_current())
                {
                    return;
                }
                self.effect(json!({"kind":"s:upload","path":format!("{}/audio/{name}",self.session_path()),"previous":previous,"upload":self.uid()}));
                self.close();
            }
            "uploaded" => {
                let Ok(percent @ 0..=100) = value.parse::<u8>() else {
                    return;
                };
                self.sessions.transport.upload_percent = (percent < 100).then_some(percent);
                if percent == 100 {
                    self.notice = self.message("Recording uploaded.").into();
                    self.session_get("s:tracks", "/audio");
                }
            }
            "upload-error" => {
                self.sessions.transport.upload_percent = None;
                self.notice = "Unable to upload audio. Check the file and refresh tracks.".into()
            }
            "media-error" => {
                if self.sessions.audio["upload"] != value {
                    return;
                }
                self.sessions.transport.failed_upload = Some(value.to_owned());
                self.sessions.transport.trimming = false;
                self.sessions.transport.start = None;
                self.sessions.transport.end = None;
                self.sessions.audio = Value::Null;
                self.notice = "Unable to play this recording.".into();
            }
            "play" => self.start_play(arg.parse().unwrap_or(usize::MAX), 0),
            "back" | "forward" if self.sessions.audio.is_object() => {
                let p = accounts::preferences::decode(&self.profile);
                let audio = &self.sessions.audio;
                let seconds = if cmd == "back" {
                    -f64::from(p.backward)
                } else {
                    f64::from(p.forward)
                };
                let at = (audio["at"].as_f64().unwrap_or_default() + seconds)
                    .max(0.)
                    .min(audio["total"].as_f64().unwrap_or(f64::MAX));
                self.effect(json!({"kind":"s:seek","at":at}));
            }
            "seek" | "toggle" => self.effect(json!({"kind":format!("s:{cmd}"),"at":value})),
            "restart" if self.active_track().is_some() => self.effect(json!({"kind":"s:restart"})),
            "progress" => {
                if let Ok(progress) = serde_json::from_str::<Value>(value)
                    && progress["upload"].is_string()
                    && progress["upload"] == self.sessions.audio["upload"]
                {
                    self.sessions.audio = progress;
                }
            }
            _ => {}
        }
    }
    pub(super) fn start_play(&mut self, index: usize, offset: u64) {
        let track = &self.sessions.tracks[index];
        let key = s(track, "track");
        if !track_key(key) || !self.can_hear_session() {
            return;
        }
        let path = format!("{}/audio/{key}", self.session_path());
        let tag = format!("s:listen:{}", self.uid());
        self.sessions.transport.failed_upload = None;
        self.sessions.listen =
            json!({"kind":"s:play","tag":tag,"path":path,"upload":track["upload_id"],"at":offset});
        if track["content_type"] == "audio/wav" && track["size"].as_u64().is_some_and(|n| n > 44) {
            self.sessions.listen["size"] = track["size"].clone();
            self.sessions.listen["window"] = json!(quill_design::transcript::PHONE_WAVE_SECONDS);
        }
        self.request(&tag, "POST", &format!("{path}/listen"), Value::Null);
    }
    pub(crate) fn listen_failed(&mut self, tag: &str) {
        if self.sessions.listen["tag"] == tag {
            let effect = self.sessions.listen.take();
            self.sessions.transport.failed_upload = effect["upload"].as_str().map(str::to_owned);
        }
    }

    pub(super) fn audio_reply(&mut self, tag: &str, data: Value) {
        if !self.can_hear_session() {
            return;
        }
        if matches!(tag, "s:tracks" | "s:cue") {
            self.sessions.tracks = data;
            if self.sessions.listen.is_object()
                && !rows(&self.sessions.tracks)
                    .iter()
                    .any(|track| track["upload_id"] == self.sessions.listen["upload"])
            {
                self.sessions.listen = Value::Null;
            }
        }
        match tag {
            "s:tracks" => {
                if self.sessions.audio.is_object() && self.active_track().is_none() {
                    self.sessions.transport.trimming = false;
                    self.sessions.transport.start = None;
                    self.sessions.transport.end = None;
                    self.sessions.audio = Value::Null;
                    self.effect(json!({"kind":"s:stop-playback"}));
                }
            }
            "s:cue" => {
                if let Some((source, at)) = self.sessions.play.take() {
                    let preferred = match source.as_str() {
                        "Discord" | "Speaker" | "speaker" => "speaker",
                        "microphone" | "Microphone" => "microphone",
                        _ => "mixed",
                    };
                    let tracks = rows(&self.sessions.tracks);
                    if let Some(i) = tracks
                        .iter()
                        .position(|v| v["track"] == preferred)
                        .or_else(|| tracks.iter().position(|v| v["track"] == "mixed"))
                    {
                        self.start_play(i, at);
                    } else {
                        self.notice = "No recording matches this entry.".into();
                    }
                }
            }
            _ if self.sessions.listen["tag"] == tag => {
                let effect = self.sessions.listen.take();
                if rows(&self.sessions.tracks)
                    .iter()
                    .any(|track| track["upload_id"] == effect["upload"])
                {
                    self.sessions.transport.trimming = false;
                    self.sessions.transport.start = None;
                    self.sessions.transport.end = None;
                    self.sessions.audio = json!({"upload":effect["upload"],"paused":false});
                    let mut effect = effect;
                    effect["volume"] = json!(self.sessions.transport.volume);
                    effect["rate"] = json!(self.sessions.transport.speed);
                    self.effect(effect);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn contains(view: &Node, action: &str) -> bool {
        view.action == action || view.children.iter().any(|child| contains(child, action))
    }
    #[test]
    fn clip_download_requires_copy_access_and_a_current_wav_upload() {
        let mut app = App {
            workspace: json!({"id":"demo"}),
            selected: json!({"id":"coast/beacon"}),
            ..App::default()
        };
        app.sessions.tracks =
            json!([{"track":"mixed","upload_id":"take","size":320044,"content_type":"audio/wav"}]);
        app.sessions.audio = json!({"upload":"take","total":10});
        app.sessions.transport.start = Some(1.);
        app.sessions.transport.end = Some(2.);
        assert!(contains(&app.player_view(), "s:clip"));
        assert!(format!("{:?}", app.player_view()).contains("16 MiB"));
        app.sessions_action("s:clip", "");
        assert_eq!(
            app.effects.pop(),
            Some(
                json!({"kind":"s:clip","size":320044,"upload":"take","start":1000,"end":2000,
            "path":"/workspaces/demo/sessions/coast/beacon/audio/mixed"})
            )
        );
        app.selected["access"] = json!({"copy":false});
        app.sessions_action("s:clip", "");
        assert!(!contains(&app.player_view(), "s:clip"));
        assert!(format!("{:?}", app.player_view()).contains("requires copy access"));
        app.selected["access"] = json!({});
        app.sessions.tracks[0]["content_type"] = json!("audio/ogg");
        assert!(format!("{:?}", app.player_view()).contains("PCM WAV track"));
        app.sessions_action("s:clip", "");
        assert!(app.effects.is_empty());
    }

    #[test]
    fn marked_job_drafts_pin_the_playing_take_and_require_confirmation() {
        let mut app = App {
            tab: "Transcript".into(),
            workspace: json!({"role":"owner"}),
            selected: json!({"id":"coast/beacon","revision":3}),
            transcript: json!({"version":3}),
            ..App::default()
        };
        app.sessions.tracks =
            json!([{"track":"mixed","upload_id":"mix"},{"track":"speaker","upload_id":"s1"}]);
        app.sessions.audio = json!({"upload":"s1","total":60});
        app.sessions.transport.start = Some(0.0126);
        app.sessions.transport.end = Some(29.3487);
        assert!(contains(&app.player_view(), "s:job-selection"));
        app.sessions_action("s:job-selection", "");
        assert!(app.effects.is_empty());
        assert_eq!(app.modal, "s:job");
        assert_eq!(app.get("job-range"), "true");
        assert_eq!(app.get("start"), "0.013");
        assert_eq!(app.get("end"), "29.349");
        app.sessions.tracks[1]["upload_id"] = json!("replacement");
        app.sessions_action("s:submit", "");
        assert!(app.effects.is_empty());
        app.sessions.tracks[1]["upload_id"] = json!("s1");
        app.selected["access"] = json!({"audio":false});
        app.sessions_action("s:submit", "");
        assert!(app.effects.is_empty());
        app.selected["access"] = json!({});
        app.set("end", "61");
        app.sessions_action("s:submit", "");
        assert!(app.effects.is_empty());
        app.set("end", "29.349");
        app.sessions_action("s:submit", "");
        app.sessions_action("s:submit", "");
        assert_eq!(app.effects.len(), 1);
        assert_eq!(
            app.effects[0]["body"],
            json!({
                "kind":"rewhisper","version":3,"track":"speaker","upload_id":"s1",
                "operation_id":app.sessions.operation, "start_ms":13, "end_ms":29349
            })
        );
        app.sessions_reply("s:submitted", json!({}));
        assert_eq!(app.notice, "Job received");
        assert_eq!(app.tab, "Transcript");
        app.selected["access"] = json!({"copy":false});
        assert!(!contains(&app.player_view(), "s:job-selection"));
    }

    #[test]
    fn clip_requires_ordered_points_on_the_active_granted_track() {
        let mut app = App::default();
        app.sessions.tracks = json!([{"track":"mixed","upload_id":"x"}]);
        app.sessions.audio = json!({"upload":"x","at":2.5,"total":60});
        app.audio_action("mark-in", "", "");
        app.audio_action("mark-out", "", "");
        assert!(app.sessions.transport.end.is_none());
        app.sessions.audio["at"] = json!(6.2);
        app.audio_action("mark-out", "", "");
        app.audio_action("play-range", "", "");
        assert_eq!(
            app.effects.last(),
            Some(&json!({"kind":"s:play-range","at":2.5,"end":6.2}))
        );
        app.sessions_reply("s:tracks", json!([]));
        assert!(app.sessions.transport.start.is_none());
        assert!(!contains(&app.player_view(), "s:play-range"));
    }

    #[test]
    fn disclosure_is_responsive_and_preserves_the_reviewed_selection() {
        let mut app = App {
            tab: "Transcript".into(),
            compact: true,
            ..App::default()
        };
        app.sessions.tracks =
            json!([{"track":"mixed","upload_id":"x"},{"track":"microphone","upload_id":"y"}]);
        let audio = json!({"upload":"x","at":2.5,"total":60,"paused":true});
        app.sessions.audio = audio.clone();
        let compact = app.player_view();
        assert!(compact.has("player-compact"));
        for action in ["s:toggle", "s:seek", "s:rate", "s:player-details"] {
            assert!(contains(&compact, action));
        }
        for action in ["s:volume", "s:choose-track", "s:mark-in"] {
            assert!(!contains(&compact, action));
        }
        app.compact = false;
        assert!(contains(&app.player_view(), "s:volume"));
        app.compact = true;
        app.sessions_action("s:player-details", "");
        for action in ["s:volume", "s:choose-track", "s:mark-in", "s:playing-line"] {
            assert!(contains(&app.player_view(), action));
        }
        app.sessions.transport.start = Some(1.);
        app.sessions.transport.end = Some(2.);
        app.sessions_action("s:player-details", "");
        app.compact = false;
        assert!(!contains(&app.player_view(), "s:play-range"));
        app.sessions_action("s:player-details", "");
        assert!(contains(&app.player_view(), "s:play-range"));
        assert!(app.effects.is_empty());
        assert_eq!(app.sessions.audio, audio);
        app.selected = json!({"access":{"audio":false}});
        app.sessions_action("s:player-details", "");
        assert!(app.player_expanded());
        assert!(!contains(&app.sessions_view(), "s:player-details"));
    }

    #[test]
    fn trim_changes_only_the_active_take_and_requires_selection() {
        let mut app = App::default();
        app.sessions.tracks = json!([{"track":"mixed","upload_id":"take"}]);
        app.sessions.audio = json!({"upload":"take","at":8,"total":10});
        app.sessions.transport.start = Some(1.);
        app.sessions.transport.end = Some(4.);
        app.sessions_action("s:trim", "");
        app.sessions_action("s:nudge:a+", "");
        assert_eq!(app.sessions.transport.start, Some(1.1));
        app.sessions_action("s:nudge:b-", "");
        assert_eq!(app.sessions.transport.end, Some(3.9));
        app.sessions.tracks = json!([]);
        app.sessions_action("s:nudge:b-", "");
        assert_eq!(app.sessions.transport.end, Some(3.9));
    }

    #[test]
    fn phone_detail_needs_an_active_pcm_track_but_not_precomputed_peaks() {
        let mut app = App::default();
        app.sessions.tracks =
            json!([{"track":"mixed","upload_id":"take","content_type":"audio/wav","size":2880044}]);
        app.sessions.audio = json!({"upload":"take","at":30,"total":90});
        let detail = |a: &App| {
            a.player_view()
                .children
                .iter()
                .any(|n| n.has("audio-detail"))
        };
        app.compact = false;
        assert!(!detail(&app));
        app.compact = true;
        assert!(detail(&app));
        app.sessions.tracks[0]["peaks"] = json!("80".repeat(1024));
        assert!(detail(&app));
        app.sessions.audio["total"] = json!(30);
        assert!(!detail(&app));
        app.sessions.audio["total"] = json!(90);
        app.sessions.tracks[0]["content_type"] = json!("audio/mp4");
        assert!(!detail(&app));
        app.sessions.tracks[0]["content_type"] = json!("audio/wav");
        app.sessions.audio["upload"] = json!("old");
        assert!(!detail(&app));
    }

    #[test]
    fn waveform_keeps_relative_marks_in_both_layouts_until_revocation() {
        let mut app = App::default();
        app.sessions.tracks =
            json!([{"track":"mixed","upload_id":"take","peaks":"80".repeat(1024)}]);
        app.sessions.audio = json!({"upload":"take","at":30,"total":40});
        app.sessions.transport.start = Some(10.);
        app.sessions.transport.end = Some(20.);
        for compact in [true, false] {
            app.compact = compact;
            let view = app.player_view();
            let wave = view
                .children
                .iter()
                .find(|n| n.has("audio-overview"))
                .expect("overview");
            assert_eq!(wave.children[0].min, "25");
            assert_eq!(wave.children[0].max, "50");
            assert_eq!(wave.children[1].value, "75");
        }
        app.sessions_reply(
            "s:tracks",
            json!([{"track":"mixed","upload_id":"new","peaks":"80".repeat(1024)}]),
        );
        assert!(
            app.player_view()
                .children
                .iter()
                .find(|n| n.has("audio-overview"))
                .expect("overview")
                .children
                .is_empty()
        );
    }

    #[test]
    fn only_position_changes_can_skip_a_full_paint() {
        let mut app = App::default();
        app.sessions.tracks = json!([{"track":"mixed","upload_id":"x"}]);
        app.sessions.audio = json!({"upload":"x","at":1.2,"paused":false,"total":3600});
        assert_eq!(
            app.playback_motion(r#"{"upload":"x","at":102.7,"paused":false,"total":3600}"#),
            Some((102.7, "1:42".into()))
        );
        assert_eq!(
            app.playback_motion(r#"{"upload":"y","at":800,"paused":false,"total":3600}"#),
            Some((102.7, "1:42".into()))
        );
        assert_eq!(
            app.playback_motion(r#"{"upload":"x","at":112,"paused":true,"total":3600}"#),
            None
        );
        assert_eq!(
            app.playback_motion(r#"{"upload":"x","at":112,"paused":true,"total":3700}"#),
            None
        );
    }

    #[test]
    fn track_progress_blocks_duplicate_uploads_and_recovers_on_error_or_completion() {
        let mut app = App {
            workspace: json!({"role":"owner"}),
            selected: json!({"id":"coast/bell"}),
            tab: "Audio".into(),
            ..App::default()
        };
        app.set("track-name", "mixed");
        for value in ["0", "51", "101"] {
            app.sessions_action("s:uploaded", value);
            app.sessions_action("s:upload", "");
            assert!(app.effects.is_empty());
        }
        assert_eq!(app.sessions.transport.upload_percent, Some(51));
        app.sessions_action("s:upload-error", "");
        assert!(app.sessions.transport.upload_percent.is_none());
        app.sessions_action("s:uploaded", "100");
        assert!(app.sessions.transport.upload_percent.is_none());
        assert_eq!(app.effects[0]["tag"], "s:tracks");
    }

    #[test]
    fn session_audio_is_opt_in_and_respects_the_campaign_grant() {
        let mut app = App {
            workspace: json!({"role":"owner"}),
            selected: json!({"id":"coast/bell","access":{"audio":true,"edit":true}}),
            tab: "Transcript".into(),
            ..App::default()
        };
        app.sessions_load();
        assert!(contains(&app.sessions_view(), "s:audio"));
        assert!(!contains(&app.sessions_view(), "s:upload"));
        app.sessions_reply(
            "s:tracks",
            json!([{"track":"speaker","upload_id":"first"},{"track":"mixed","upload_id":"last"}]),
        );
        assert!(contains(&app.sessions_view(), "s:toggle"));
        assert!(app.sessions.listen.is_null());
        app.sessions_action("s:audio", "");
        assert!(contains(&app.sessions_view(), "s:upload"));
        assert!(contains(&app.sessions_view(), "s:mic-open"));
        app.sessions_action("s:volume", "42");
        app.sessions_action("s:mute", "");
        assert_eq!(app.sessions.transport.volume, 0);
        app.sessions_action("s:mute", "");
        app.sessions_action("s:rate", "125");
        app.sessions_action("s:rate", "999");
        app.sessions_action("s:toggle", "");
        assert_eq!(app.sessions.listen["upload"], "last");
        let tag = s(&app.sessions.listen, "tag").to_owned();
        app.sessions_reply(&tag, Value::Null);
        let play = app.effects.last().expect("listener");
        assert_eq!(play["volume"], 42);
        assert_eq!(play["rate"], 125);
        app.selected["access"]["audio"] = json!(false);
        assert!(!contains(&app.sessions_view(), "s:toggle"));
        assert!(!contains(&app.sessions_view(), "s:audio"));
        app.sessions_action("s:mic-open", "");
        assert!(!app.sessions.room.watching);
    }

    #[test]
    fn cancelling_or_replacing_a_pending_take_drops_late_grants() {
        for compact in [false, true] {
            let mut app = App {
                compact,
                selected: json!({"id":"coast/bell","access":{"audio":true}}),
                tab: "Audio".into(),
                ..App::default()
            };
            app.sessions.tracks = json!([{"track":"mixed","upload_id":"a"}]);
            for cancel in [true, false] {
                app.audio_action("toggle", "", "");
                assert!(app.sessions.listen.is_object());
                let tag = s(&app.sessions.listen, "tag").to_owned();
                app.effects.clear();
                assert!(format!("{:?}", app.player_view()).contains("Cancel"));
                if cancel {
                    app.audio_action("toggle", "", "");
                } else {
                    app.audio_reply("s:tracks", json!([{"track":"mixed","upload_id":"b"}]));
                }
                app.audio_reply(&tag, Value::Null);
                assert!(app.effects.is_empty());
                assert!(app.sessions.listen.is_null());
                assert!(app.active_track().is_none());
            }
        }
    }

    #[test]
    fn playback_labels_follow_current_grant_and_ignore_stale_failures() {
        let mut app = App {
            workspace: json!({"role":"owner"}),
            selected: json!({"id":"coast/bell","access":{"audio":true}}),
            tab: "Audio".into(),
            ..App::default()
        };
        app.sessions.tracks = json!([{"track":"mixed","upload_id":"a"}]);
        let status = |a: &App| a.player_view().children[0].children[2].message;
        assert_eq!(status(&app), Some("Ready"));
        app.start_play(0, 0);
        let tag = s(&app.sessions.listen, "tag").to_owned();
        assert_eq!(status(&app), Some("Loading…"));
        app.listen_failed("other");
        assert_eq!(status(&app), Some("Loading…"));
        app.listen_failed(&tag);
        assert_eq!(status(&app), Some("Unavailable"));
        app.start_play(0, 0);
        let tag = s(&app.sessions.listen, "tag").to_owned();
        app.audio_reply(&tag, Value::Null);
        app.audio_action(
            "progress",
            "",
            r#"{"upload":"a","paused":false,"total":20,"at":1,"buffering":true}"#,
        );
        assert_eq!(status(&app), Some("Buffering…"));
        assert!(
            app.playback_motion(r#"{"upload":"a","paused":false,"total":20,"at":2}"#)
                .is_none()
        );
        assert_eq!(status(&app), None);
        app.audio_action("media-error", "", "old");
        assert_eq!(status(&app), None);
        app.audio_action("media-error", "", "a");
        assert_eq!(status(&app), Some("Unavailable"));
    }

    #[test]
    fn player_localises_controls_without_translating_track_names() {
        let mut app = App {
            labels: crate::runtime::labels(&[json!("de")]),
            ..App::default()
        };
        app.sessions.tracks = json!([{"track":"Play","upload_id":"track"}]);
        let player = app.player_view();
        let controls = &player.children[0].children;
        assert_eq!(controls[0].hint, "Abspielen Play");
        assert_eq!(controls[1].text, "Play");
        assert_eq!(controls[3].hint, app.labels["Playback position"]);
    }

    #[test]
    fn selected_track_follows_the_transport_and_never_assumes_a_grant() {
        let mut app = App {
            workspace: json!({"role":"owner"}),
            selected: json!({"id":"coast/bell","access":{"audio":true}}),
            tab: "Audio".into(),
            ..App::default()
        };
        let tracks =
            json!([{"track":"speaker","upload_id":"first"},{"track":"mixed","upload_id":"last"}]);
        app.sessions_reply("s:tracks", tracks.clone());
        let selected = |app: &App| {
            app.audio_view()
                .children
                .into_iter()
                .filter(|child| child.has("selected-track"))
                .map(|child| child.children[0].text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(selected(&app), ["mixed"]);
        assert!(app.sessions.audio.is_null() && app.sessions.listen.is_null());
        assert!(!contains(&app.audio_view(), "s:play:1"));
        assert!(contains(&app.audio_view(), "s:play:0"));
        app.sessions_action("s:play:0", "");
        assert_eq!(selected(&app), ["mixed"]);
        let tag = s(&app.sessions.listen, "tag").to_owned();
        app.sessions_reply(&tag, Value::Null);
        assert_eq!(selected(&app), ["speaker"]);
        app.sessions_reply(
            "s:tracks",
            json!([tracks[1],{"track":"speaker","upload_id":"new"}]),
        );
        assert_eq!(selected(&app), ["mixed"]);
        assert!(app.sessions.audio.is_null());
        app.selected["access"]["audio"] = json!(false);
        assert!(selected(&app).is_empty());
        assert!(!contains(&app.audio_view(), "s:toggle"));
    }

    #[test]
    fn jump_uses_recording_offsets_and_preserves_playback() {
        let mut app = App {
            tab: "Transcript".into(),
            transcript: json!({"lines":[{"id":"one","recording_offset_ms":0},{"id":"two","recording_offset_ms":1000},{"id":"three","recording_offset_ms":2000}]}),
            ..App::default()
        };
        app.sessions.tracks = json!([{"track":"mixed","upload_id":"x"}]);
        app.sessions.audio = json!({"upload":"x","at":1.2});
        app.sessions_action("s:playing-line", "");
        app.resolve_feed_jump();
        assert_eq!(app.sessions.focus_offset, Some(1));
        assert_eq!(app.sessions.audio["upload"], "x");
    }

    #[test]
    fn transport_is_bound_to_the_reviewed_upload_even_after_replacement() {
        let mut app = App {
            tab: "Audio".into(),
            ..App::default()
        };
        app.audio_reply("s:tracks", json!([{"track":"mixed","upload_id":"old"}]));
        app.start_play(0, 0);
        let tag = s(&app.sessions.listen, "tag").to_owned();
        app.audio_reply(&tag, Value::Null);
        app.audio_action("progress", "", r#"{"upload":"old","at":2,"paused":true}"#);
        assert_eq!(app.sessions.audio["at"], 2);
        assert_eq!(
            app.audio_view().children.last().expect("track").class,
            "row audio-track selected-track"
        );
        app.audio_reply("s:tracks", json!([{"track":"mixed","upload_id":"new"}]));
        assert_eq!(app.effects.last().expect("stop")["kind"], "s:stop-playback");
        app.audio_action("progress", "", r#"{"upload":"old","at":5}"#);
        assert!(app.sessions.audio.is_null());
    }
}
