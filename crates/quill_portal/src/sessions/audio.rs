//! Playback is tied to an upload and a recording offset, never a wall time.
use super::*;
use quill_design::Glyph;

pub(super) struct Transport {
    pub(super) manage: bool,
    volume: u8,
    restore: u8,
    speed: u16,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            manage: false,
            volume: 100,
            restore: 100,
            speed: 100,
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

    pub(crate) fn playback_volume(&self) -> u8 {
        self.sessions.transport.volume
    }

    // Return a cheap update only when the transport controls are unchanged.
    // Always apply progress through the normal upload and grant checks first.
    pub(crate) fn playback_motion(&mut self, value: &str) -> Option<(f64, String)> {
        let before = &self.sessions.audio;
        let paused = before["paused"].as_bool();
        let duration = before["total"].as_f64();
        self.audio_action("progress", "", value);
        let audio = &self.sessions.audio;
        if !self.can_hear_session()
            || self.active_track().is_none()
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
        let current = if tracks.len() > 1 {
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
        let playback = self.message(if paused { "Play" } else { "Pause" });
        let mut controls = vec![
            button(playback, "s:toggle")
                .glyph(if paused { Glyph::Play } else { Glyph::Pause }.path())
                .hint(format!("{playback} {name}"))
                .class("tool-icon audio-toggle"),
            current,
            text("small", clock(at)).class("audio-elapsed"),
            seek,
            text(
                "small",
                if duration > 0. {
                    clock(duration)
                } else {
                    "–:––".to_owned()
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
            if self.tab == "Transcript" {
                controls.push(
                    command("Jump to playback position", "s:playing-line")
                        .glyph(Glyph::Jump.path())
                        .hint("Jump to playback position")
                        .class("tool-icon"),
                );
            }
        }
        group(
            "audio-player",
            vec![
                group("row audio-controls", controls),
                group("row audio-settings", settings),
                node("span").class("audio-wave"),
            ],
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
            page.push(group(
                "card",
                vec![
                    caption("h2", "Share a recording with this campaign"),
                    row(vec![
                        field("textinput", "track-name", name).hint("Track name, e.g. microphone"),
                        button(
                            if replacing {
                                "Choose replacement…"
                            } else {
                                "Choose audio and upload…"
                            },
                            "s:upload",
                        )
                        .class("primary"),
                    ]),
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
            "choose-track" => {
                if let Some(index) = rows(&self.sessions.tracks)
                    .iter()
                    .position(|t| t["track"] == value)
                {
                    self.start_play(index, 0);
                }
            }
            "playing-line" => self.jump_to_audio(),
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
            "toggle" if self.active_track().is_none() => {
                if let Some(index) = self.preferred_track() {
                    self.start_play(index, 0);
                }
            }
            "upload" | "replace" if self.can_edit_session() && self.audio_management() => {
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
                self.notice = format!("Upload · {value}%");
                if value == "100" {
                    self.session_get("s:tracks", "/audio");
                }
            }
            "upload-error" => {
                self.notice = "Unable to upload audio. Check the file and refresh tracks.".into()
            }
            "media-error" => {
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
        self.sessions.listen =
            json!({"kind":"s:play","tag":tag,"path":path,"upload":track["upload_id"],"at":offset});
        self.request(&tag, "POST", &format!("{path}/listen"), Value::Null);
    }
    pub(super) fn audio_reply(&mut self, tag: &str, data: Value) {
        if !self.can_hear_session() {
            return;
        }
        match tag {
            "s:tracks" => {
                self.sessions.tracks = data;
                if self.sessions.audio.is_object() && self.active_track().is_none() {
                    self.sessions.audio = Value::Null;
                    self.effect(json!({"kind":"s:stop-playback"}));
                }
            }
            "s:cue" => {
                self.sessions.tracks = data;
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
    fn session_audio_is_opt_in_and_respects_the_campaign_grant() {
        let mut app = App {
            workspace: json!({"role":"gm"}),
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
            workspace: json!({"role":"gm"}),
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
