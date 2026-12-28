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
    pub(super) fn job_version(&self) -> u64 {
        self.selected["revision"]
            .as_u64()
            .or_else(|| s(&self.selected, "revision").parse().ok())
            .unwrap_or_default()
    }

    pub(super) fn worker_access(&self) -> bool {
        !self.demo
            && self.can_edit_session()
            && self.can_copy_session()
            && self.selected["access"]["transcript"] != false
            && self.selected["live"] != true
            && self.job_version() > 0
    }

    pub(super) fn job_view(&self) -> Node {
        if !self.worker_access() {
            return caption("p", "Worker jobs unavailable.");
        }
        let mut panel = vec![
            row(vec![
                command("Submit a job", "s:job").class("primary"),
                command("Refresh", "s:refresh").glyph("refresh"),
            ]),
            caption(
                "small",
                "Only you can see your results. Review them before editing the transcript.",
            ),
        ];
        for job in rows(&self.sessions.jobs) {
            let id = s(job, "id");
            let status = s(job, "status");
            let mut actions = vec![];
            match status {
                "queued" | "running" => actions.push(command("Cancel", format!("s:cancel:{id}"))),
                _ => {
                    if status == "completed" {
                        actions.push(command("Full text", format!("s:result:{id}")));
                        if job["has_speech"] == true {
                            actions.push(command("Review segments", format!("s:segments:{id}")));
                        }
                    }
                    if matches!(status, "cancelled" | "failed")
                        && job["version"] == self.job_version()
                        && job["upload_id"].is_string()
                    {
                        actions.push(command("Retry now", format!("s:retry:{id}")));
                    }
                    actions.push(command("Remove", format!("s:delete:{id}")).glyph("delete"));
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
                card.push(caption(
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
            "s:job" if self.get("awaiting-job") == "true" => sheet(
                "Check submission",
                vec![
                    caption(
                        "p",
                        "Waiting for a receipt. Check here before creating another job.",
                    ),
                    text("p", self.get("prompt")),
                    command("Check jobs", "s:receipt").class("primary"),
                ],
            ),
            "s:job" => {
                let tracks = rows(&self.sessions.tracks);
                let options = if tracks.is_empty() {
                    opt(&["llm"])
                } else {
                    opt(&["whisper", "rewhisper", "llm"])
                };
                let mut fields = vec![labelled("Task", select("kind", self.get("kind"), options))];
                if self.get("kind") == "llm" {
                    fields.push(labelled(
                        "Prompt sent to the worker",
                        field("textarea", "prompt", self.get("prompt")),
                    ));
                } else {
                    fields.extend([
                        caption("small","The worker can access the complete recording even for a selected range."),
                        labelled("Recording",select("track",self.get("track"),tracks.iter().map(|v|{let t=s(v,"track");(t.into(),t.into())}).collect()).action("s:clear-diarise")),
                        labelled("Speech model",select("model",self.get("model"),opt(&["default","small","medium","turbo","large"]))),
                        labelled("Worker",select("compute",self.get("compute"),opt(&["any","cpu","gpu"]))),
                        indicator("diarise","Group voices for this job (diarisation)",self.get("diarise")=="true"),
                        caption("small","Anonymous suggestions only. Leave off for separate tracks or existing speaker labels."),
                        labelled("Start in seconds (optional)",field("number","start",self.get("start"))),
                        labelled("End in seconds (optional)",field("number","end",self.get("end"))),
                    ]);
                }
                fields.push(labelled(
                    "Start no earlier than (local time, optional)",
                    field("datetime-local", "schedule", self.get("schedule")),
                ));
                fields.push(command("Submit", "s:submit").class("primary"));
                sheet("Send to a registered worker", fields)
            }
            "s:result" => self.speech_view(),
            "s:control" => sheet(
                "Confirm job change",
                vec![
                    caption(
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
            || self.get("awaiting-job") == "true"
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
        // A dropped response does not necessarily mean the write failed.
        self.set("awaiting-job", "true");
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
            "receipt"
                if self.modal == "s:job"
                    && self.get("awaiting-job") == "true"
                    && self.session_current() =>
            {
                self.session_get(
                    "s:receipt",
                    &format!("/job-receipts/{}", self.sessions.operation),
                );
            }
            "poll" if self.tab == "Jobs" && value == path => {
                self.session_get("s:jobs", "/jobs?summary=true")
            }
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
            _ if cmd == "compare" || cmd.starts_with("speech-") => self.compare_action(cmd, value),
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
            "s:jobs" if self.tab == "Jobs" && self.worker_access() => {
                let ms = rows(&data)
                    .iter()
                    .filter_map(|job| job["check_after_ms"].as_u64())
                    .min()
                    .map(|delay| delay.saturating_add(250).clamp(1000, 86_400_000));
                self.effect(json!({"kind":"s:job-timer","ms":ms,"path":self.session_path()}));
                self.sessions.jobs = data;
            }
            "s:receipt"
                if self.modal == "s:job"
                    && self.get("awaiting-job") == "true"
                    && self.session_current() =>
            {
                if data["id"].is_string()
                    && data["version"] == self.job_version()
                    && matches!(
                        s(&data, "status"),
                        "queued" | "running" | "completed" | "failed" | "cancelled"
                    )
                {
                    self.close();
                    self.notice = format!("Job received · {}", s(&data, "status"));
                    self.session_get("s:jobs", "/jobs?summary=true");
                } else {
                    self.notice =
                        "No matching receipt yet. Check again before creating another job.".into();
                }
            }
            "s:detail"
                if rows(&self.sessions.jobs).iter().any(|job| {
                    ["id", "track", "upload_id", "version"]
                        .iter()
                        .all(|k| job[k] == data[k])
                }) =>
            {
                self.sessions.comparison = compare::Comparison::default();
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
    fn missing_job_reply_can_only_check_same_receipt() {
        let mut app = App {
            tab: "Jobs".into(),
            workspace: json!({"role":"gm"}),
            selected: json!({"id":"a/b","revision":"3"}),
            ..App::default()
        };
        app.sessions_action("s:job", "");
        app.set("prompt", "Recap");
        app.sessions_action("s:submit", "");
        app.sessions_action("s:submit", "");
        assert_eq!(app.effects.len(), 1);
        let op = app.effects[0]["body"]["operation_id"]
            .as_str()
            .expect("job")
            .to_owned();
        app.sessions_action("s:receipt", "");
        assert_eq!(
            app.effects[1]["path"],
            format!("{}/job-receipts/{op}", app.session_path())
        );
        app.sessions_reply(
            "s:receipt",
            json!({"id":"job","version":2,"status":"queued"}),
        );
        assert_eq!(app.modal, "s:job");
        app.sessions_reply(
            "s:receipt",
            json!({"id":"job","version":3,"status":"queued"}),
        );
        assert!(app.modal.is_empty());
    }
    #[test]
    fn speech_windows_are_bounded_milliseconds() {
        assert_eq!(interval("", "30.05"), Some((0, 30050)));
        assert_eq!(interval("4", "4"), None);
        assert_eq!(interval("-1", "2"), None);
        assert_eq!(interval("0", "4294967.296"), None);
    }
}
