//! Playback is tied to an upload and a recording offset, never a wall time.
use super::*;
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

    pub(super) fn player_view(&self) -> Node {
        let audio = &self.sessions.audio;
        let at = audio["at"].as_f64().unwrap_or(0.);
        let duration = audio["total"].as_f64().unwrap_or(0.).max(0.);
        let mut seek = field("range", "playback", at.to_string())
            .class("pwq-seek")
            .hint("Playback position")
            .action("s:seek");
        seek.min = "0".into();
        seek.max = duration.to_string();
        seek.step = "0.1".into();
        let prefs = accounts::preferences::decode(&self.profile);
        let name = self.active_track().map_or("", |track| s(track, "track"));
        group(
            "card audio-player",
            vec![
                row(vec![
                    text("strong", name),
                    node("span").class("spacer"),
                    text("small", format!("{} / {}", clock(at), clock(duration))),
                ]),
                node("span").class("audio-wave"),
                seek,
                row(vec![
                    button(format!("−{} s", prefs.backward), "s:back").hint("Skip back"),
                    button(
                        if audio["paused"] == true {
                            "Play"
                        } else {
                            "Pause"
                        },
                        "s:toggle",
                    ),
                    button(format!("+{} s", prefs.forward), "s:forward").hint("Skip forward"),
                    command("Restart", "s:restart"),
                ]),
            ],
        )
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
        if self.sessions.audio.is_object() {
            page.push(self.player_view());
        }
        for (i, t) in rows(&self.sessions.tracks).iter().enumerate() {
            let mb = t["size"].as_f64().unwrap_or_default() / 1048576.;
            let active = self
                .active_track()
                .is_some_and(|v| v["upload_id"] == t["upload_id"]);
            page.push(group(
                if active {
                    "row audio-track selected-track"
                } else {
                    "row audio-track"
                },
                vec![
                    text("strong", s(t, "track")),
                    text("small", format!("{mb:.1} MiB")),
                    if active {
                        caption("small", "Selected")
                    } else {
                        command("Play", format!("s:play:{i}")).class("cue")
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
            "upload" | "replace" if self.can_edit_session() && self.tab == "Audio" => {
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
                        "Discord" | "speaker" => "speaker",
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
