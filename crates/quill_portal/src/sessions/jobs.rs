//! Delegated work is opt-in and scoped to a single transcript revision.
use super::*;

fn interval(start: &str, end: &str) -> Option<(u32, u32)> {
    let ms = |value: &str| {
        let n = (value.parse::<f64>().ok()? * 1000.).round();
        (0. ..=f64::from(u32::MAX)).contains(&n).then_some(n as u32)
    };
    let start = if start.is_empty() { 0 } else { ms(start)? };
    let end = ms(end)?;
    (start < end).then_some((start, end))
}

impl App {
    fn job_version(&self) -> u64 {
        self.selected["revision"]
            .as_u64()
            .or_else(|| s(&self.selected, "revision").parse().ok())
            .unwrap_or_default()
    }

    fn worker_access(&self) -> bool {
        !self.demo
            && self.can_edit_session()
            && self.can_copy_session()
            && self.selected["access"]["transcript"] != false
            && self.selected["live"] != true
            && self.job_version() > 0
    }

    pub(super) fn job_view(&self) -> Node {
        if !self.worker_access() {
            return text("p", "Worker jobs unavailable.");
        }
        let mut panel = vec![
            row(vec![
                button("Submit a job", "s:job").class("primary"),
                button("Refresh", "s:refresh").glyph("refresh"),
            ]),
            text(
                "small",
                "Only you can see your results. Review them before editing the transcript.",
            ),
        ];
        for job in rows(&self.sessions.jobs) {
            let id = s(job, "id");
            let status = s(job, "status");
            let mut actions = vec![];
            match status {
                "queued" | "running" => actions.push(button("Cancel", format!("s:cancel:{id}"))),
                _ => {
                    if status == "completed" {
                        actions.push(button("Full text", format!("s:result:{id}")));
                        if job["has_speech"] == true {
                            actions.push(button("Review segments", format!("s:segments:{id}")));
                        }
                    }
                    if matches!(status, "cancelled" | "failed")
                        && job["version"] == self.job_version()
                        && job["upload_id"].is_string()
                    {
                        actions.push(button("Retry now", format!("s:retry:{id}")));
                    }
                    actions.push(button("Remove", format!("s:delete:{id}")).glyph("delete"));
                }
            }
            let mut card = vec![
                text(
                    "h3",
                    [
                        s(job, "kind"),
                        s(job, "track"),
                        status,
                        s(job, "phase"),
                        s(job, "model"),
                        s(job, "compute"),
                    ]
                    .into_iter()
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                ),
                text(
                    "small",
                    format!("Revision {} · Attempt {}", job["version"], job["attempts"]),
                ),
                row(actions),
            ];
            if job["version"] != self.job_version() {
                card.push(text(
                    "small",
                    "This job belongs to an earlier transcript revision.",
                ));
            }
            panel.push(group("card", card));
        }
        group("", panel)
    }

    pub(super) fn job_modal(&self) -> Node {
        match self.modal.as_str() {
            "s:job" => {
                let tracks = rows(&self.sessions.tracks);
                let options = if tracks.is_empty() {
                    opt(&["llm"])
                } else {
                    opt(&["whisper", "rewhisper", "llm"])
                };
                let mut fields = vec![label("Task", select("kind", self.get("kind"), options))];
                if self.get("kind") == "llm" {
                    fields.push(label(
                        "Prompt sent to the worker",
                        field("textarea", "prompt", self.get("prompt")),
                    ));
                } else {
                    fields.extend([
                        text("small","The worker can access the complete recording even for a selected range."),
                        label("Recording",select("track",self.get("track"),tracks.iter().map(|v|{let t=s(v,"track");(t.into(),t.into())}).collect()).action("s:clear-diarise")),
                        label("Speech model",select("model",self.get("model"),opt(&["default","small","medium","turbo","large"]))),
                        label("Worker",select("compute",self.get("compute"),opt(&["any","cpu","gpu"]))),
                        indicator("diarise","Group voices for this job (diarisation)",self.get("diarise")=="true"),
                        text("small","Anonymous suggestions only. Leave off for separate tracks or existing speaker labels."),
                        label("Start in seconds (optional)",field("number","start",self.get("start"))),
                        label("End in seconds (optional)",field("number","end",self.get("end"))),
                    ]);
                }
                fields.push(label(
                    "Start no earlier than (local time, optional)",
                    field("datetime-local", "schedule", self.get("schedule")),
                ));
                fields.push(button("Submit", "s:submit").class("primary"));
                dialog("Send to a registered worker", fields)
            }
            "s:result" => {
                let mut parts = vec![];
                let job = &self.sessions.details;
                if let Some(result) = job["result"].as_str() {
                    parts.push(text("p", result));
                }
                if self.sessions.audio.is_object() {
                    parts.push(self.player_view());
                }
                for (i, segment) in arr(job, "segments").iter().enumerate() {
                    let at = segment["start_ms"].as_u64().unwrap_or(0);
                    let stamp = format!("{}:{:02}.{:03}", at / 60000, at / 1000 % 60, at % 1000);
                    parts.push(row(vec![
                        button(stamp, format!("s:segment:{i}"))
                            .class("cue")
                            .disabled(job["current_audio"] != true),
                        text("p", s(segment, "text")),
                    ]));
                }
                dialog("Worker result", parts)
            }
            "s:control" => dialog(
                "Confirm job change",
                vec![
                    text(
                        "p",
                        "Cancelling does not revoke input already sent. Retrying sends the original recording and settings.",
                    ),
                    button(self.get("control"), "s:control"),
                ],
            ),
            _ => self.review_modal(),
        }
    }

    fn submit_job(&mut self, stamp: Option<u64>) {
        if self.modal != "s:job"
            || !self.session_current()
            || !self.worker_access()
            || self.get("job-version") != self.job_version().to_string()
        {
            return;
        }
        let kind = self.get("kind");
        let mut spec = json!({"kind":kind,"version":self.job_version(),"operation_id":self.sessions.operation});
        if kind == "llm" {
            if self.get("prompt").trim().is_empty() {
                self.notice = "Enter a prompt.".into();
                return;
            }
            spec["prompt"] = json!(self.get("prompt"));
        } else {
            let Some(track) = rows(&self.sessions.tracks)
                .iter()
                .find(|r| r["track"] == self.get("track"))
            else {
                return;
            };
            spec["track"] = track["track"].clone();
            spec["upload_id"] = track["upload_id"].clone();
            for key in ["model", "compute"] {
                if !matches!(self.get(key), "default" | "any" | "") {
                    spec[key] = json!(self.get(key));
                }
            }
            if self.get("diarise") == "true" {
                spec["diarise"] = json!(true);
            }
            if !self.get("start").is_empty() || !self.get("end").is_empty() {
                let Some((start, end)) = interval(self.get("start"), self.get("end")) else {
                    self.notice = "Set an end time after the start, in seconds.".into();
                    return;
                };
                spec["start_ms"] = json!(start);
                spec["end_ms"] = json!(end);
            }
        }
        if let Some(ms) = stamp {
            spec["not_before_ms"] = json!(ms);
        } else if !self.get("schedule").is_empty() {
            let local = self.get("schedule");
            if local.len() != 16
                || !local.is_ascii()
                || !local.as_bytes().iter().enumerate().all(|(i, c)| match i {
                    4 | 7 => *c == b'-',
                    10 => *c == b'T',
                    13 => *c == b':',
                    _ => c.is_ascii_digit(),
                })
            {
                self.notice = "Use YYYY-MM-DDTHH:MM in local time.".into();
                return;
            }
            self.effect(
                json!({"kind":"s:timestamp","local":local,"operation":self.sessions.operation}),
            );
            return;
        }
        self.request(
            "s:submitted",
            "POST",
            &format!("{}/jobs", self.session_path()),
            spec,
        );
    }

    pub(super) fn job_action(&mut self, cmd: &str, arg: &str, value: &str) {
        let path = self.session_path();
        if !self.worker_access() {
            self.audio_action(cmd, arg, value);
            return;
        }
        match cmd {
            "refresh" => self.session_get("s:jobs", "/jobs?summary=true"),
            "job" => {
                let track = s(&self.sessions.tracks[0], "track").to_owned();
                self.open_session("s:job");
                self.set("job-version", self.job_version());
                self.set("kind", if track.is_empty() { "llm" } else { "whisper" });
                self.set("track", track);
                self.set("model", "default");
                self.set("compute", "any");
            }
            "clear-diarise" => self.set("diarise", "false"),
            "submit" => self.submit_job(None),
            "scheduled" if self.modal == "s:job" => {
                let reply: Value = serde_json::from_str(value).unwrap_or_default();
                if reply["operation"] != self.sessions.operation
                    || reply["local"] != self.get("schedule")
                {
                    return;
                }
                if let Some(ms) = reply["stamp"].as_u64() {
                    self.submit_job(Some(ms));
                } else {
                    self.notice = "Choose a valid local date and time.".into();
                }
            }
            "result" | "segments" if rows(&self.sessions.jobs).iter().any(|j| j["id"] == arg) => {
                let suffix = if cmd == "result" { "?result=true" } else { "" };
                self.session_get("s:detail", &format!("/jobs/{arg}{suffix}"));
            }
            "segment" => {
                let job = &self.sessions.details;
                if job["current_audio"] == true
                    && let Some(pos) = rows(&self.sessions.tracks).iter().position(|v| {
                        v["upload_id"] == job["upload_id"] && v["track"] == job["track"]
                    })
                    && let Some(at) =
                        job["segments"][arg.parse::<usize>().unwrap_or(usize::MAX)]["start_ms"]
                            .as_u64()
                {
                    self.start_play(pos, at);
                }
            }
            "delete" | "retry" | "cancel"
                if rows(&self.sessions.jobs).iter().any(|j| j["id"] == arg) =>
            {
                self.open_session("s:control");
                self.set("control", cmd);
                self.set("job", arg);
            }
            "control" if self.modal == "s:control" && self.session_current() => {
                let url = format!("{path}/jobs/{}", self.get("job"));
                match self.get("control") {
                    "delete" => self.request("s:submitted", "DELETE", &url, Value::Null),
                    c @ ("retry" | "cancel") => {
                        self.request("s:submitted", "POST", &format!("{url}/{c}"), Value::Null)
                    }
                    _ => {}
                }
            }
            _ if cmd.starts_with("review") => self.review_action(cmd, arg),
            _ => self.audio_action(cmd, arg, value),
        }
    }

    pub(super) fn job_reply(&mut self, tag: &str, data: Value) {
        match tag {
            "s:jobs" => self.sessions.jobs = data,
            "s:detail"
                if rows(&self.sessions.jobs).iter().any(|job| {
                    ["id", "track", "upload_id", "version"]
                        .iter()
                        .all(|k| job[k] == data[k])
                }) =>
            {
                self.sessions.details = data;
                self.open_session("s:result");
            }
            "s:submitted" => {
                self.close();
                self.session_get("s:jobs", "/jobs?summary=true");
            }
            "s:reviews" if data["version"] == self.transcript["version"] => {
                self.sessions.reviews = data
            }
            "s:reviewed" => {
                self.sessions.operation = self.uid();
                self.modal = "s:reviews".into();
                self.session_get("s:reviews", "/intelligence");
            }
            _ => self.audio_reply(tag, data),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_windows_are_bounded_milliseconds() {
        assert_eq!(interval("", "30.05"), Some((0, 30050)));
        assert_eq!(interval("4", "4"), None);
        assert_eq!(interval("-1", "2"), None);
        assert_eq!(interval("0", "4294967.296"), None);
    }
}
