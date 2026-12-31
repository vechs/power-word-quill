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

fn task_label(task: &str) -> &'static str {
    match task {
        "whisper" => "Transcription",
        "rewhisper" => "Rewhisper",
        "llm" => "Text prompt",
        _ => "Worker task",
    }
}

impl App {
    fn worker_signal(&self, task: &str) -> Node {
        caption(
            "small",
            if !self.sessions.recent_workers.is_array() {
                "Worker availability unknown. Jobs wait for a matching workspace worker."
            } else if rows(&self.sessions.recent_workers)
                .iter()
                .any(|v| v == task)
            {
                "A worker for this task checked in during the last two minutes. Availability depends on your model and device selection."
            } else {
                "No recent worker for this task. Your job will wait in the queue."
            },
        )
    }

    pub(super) fn job_version(&self) -> u64 {
        self.selected["revision"]
            .as_u64()
            .or_else(|| s(&self.selected, "revision").parse().ok())
            .unwrap_or_default()
    }

    pub(crate) fn refresh_jobs(&mut self) {
        self.session_get("s:jobs", "/jobs?summary=true&availability=true");
    }

    pub(crate) fn job_interval(&self) -> u32 {
        let jobs = rows(&self.sessions.jobs);
        let active = jobs.iter().any(|job| {
            matches!(s(job, "status"), "queued" | "running")
                && !matches!(s(job, "queue_state"), "scheduled" | "expired")
        });
        // The lease or scheduled start may arrive before a fallback poll.
        jobs.iter()
            .filter_map(|job| job["check_after_ms"].as_u64())
            .map(|ms| ms.saturating_add(250).clamp(1000, 60_000) as u32)
            .fold(if active { 5_000 } else { 60_000 }, u32::min)
    }

    pub(crate) fn worker_access(&self) -> bool {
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
                refresh_button("Refresh", "s:refresh"),
            ]),
            caption(
                "small",
                "Only you can see your results. Review them before editing the transcript.",
            ),
        ];
        if rows(&self.sessions.jobs).is_empty() {
            panel.push(caption("p","No recent jobs for this session. Send a text prompt or select a recording for transcription."));
            if rows(&self.sessions.tracks).is_empty() && self.can_hear_session() {
                panel.push(
                    command("Share a recording", "tab:Audio")
                        .glyph(quill_design::Glyph::AudioBars.path()),
                );
            }
        }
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
                        self.message(task_label(s(job, "kind"))),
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
            if let Some(status) = match s(job, "queue_state") {
                "expired" => {
                    Some("Worker stopped responding. Waiting for the server to recover the job.")
                }
                "scheduled" => Some("Scheduled for later."),
                "waiting" => Some("Waiting for a matching worker."),
                _ => None,
            } {
                card.push(caption("small", status));
            }
            if let Some(earlier) = job["earlier"].as_u64() {
                card.push(text(
                    "small",
                    format!("Your earlier jobs in this session · {earlier}"),
                ));
            }
            if let Some(seconds) = job["estimate_seconds"].as_f64() {
                card.push(text(
                    "small",
                    format!(
                        "Estimated processing time · {} min based on similar jobs",
                        (seconds / 60.).ceil().max(1.)
                    ),
                ));
            }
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

    fn audio_range_fields(&self, fields: &mut Vec<Node>) {
        let start = self.get("start");
        let end = self.get("end");
        let summary = if start.is_empty() && end.is_empty() {
            rows(&self.sessions.tracks)
                .iter()
                .find(|t| t["track"] == self.get("track"))
                .and_then(|t| t["size"].as_f64())
                .map_or_else(
                    || self.message("Full track").to_owned(),
                    |size| {
                        format!(
                            "{} · {:.1} MiB",
                            self.message("Full track"),
                            size / 1048576.
                        )
                    },
                )
        } else if let Some((a, b)) = interval(start, end) {
            format!("{}–{} s", f64::from(a) / 1000., f64::from(b) / 1000.)
        } else {
            self.message("Check times").to_owned()
        };
        let expanded = self.get("job-range") == "true";
        fields.push(disclosure(
            format!("{} · {summary}", self.message("Audio range")),
            "s:job-range",
            expanded,
        ));
        if expanded {
            fields.extend([
                labelled(
                    "Start in seconds (optional)",
                    field("number", "start", start),
                ),
                labelled(
                    "End in seconds (required for a range)",
                    field("number", "end", end),
                ),
            ]);
            if let Some((from, to)) = interval(start, end) {
                fields.push(text(
                    "small",
                    self.message_with(
                        "{} minutes of audio",
                        &[&format!("{:.1}", f64::from(to - from) / 60_000.)],
                    ),
                ));
            }
        }
    }

    fn worker_fields(&self, fields: &mut Vec<Node>) {
        let schedule = self.get("schedule");
        let when = if schedule.is_empty() {
            self.message("As soon as available").to_owned()
        } else {
            self.message_with("{} local", &[&schedule.replace('T', " ")])
        };
        let speech = self.get("kind") != "llm";
        let summary = if speech {
            let worker = match self.get("compute") {
                "cpu" => "CPU",
                "gpu" => "GPU",
                _ => self.message("Any worker"),
            };
            format!("{worker} · {when}")
        } else {
            format!("{} · {when}", self.message("Schedule"))
        };
        let expanded = self.get("job-plan") == "true";
        fields.push(disclosure(summary, "s:job-plan", expanded));
        if expanded {
            if speech {
                fields.push(labelled(
                    "Worker",
                    select(
                        "compute",
                        self.get("compute"),
                        vec![
                            ("any".into(), self.message("Any worker").into()),
                            ("cpu".into(), "CPU".into()),
                            ("gpu".into(), "GPU".into()),
                        ],
                    ),
                ));
            }
            fields.push(labelled(
                "Start no earlier than (local time, optional)",
                field("datetime-local", "schedule", schedule),
            ));
        }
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
                    refresh_button("Check jobs", "s:receipt"),
                ],
            ),
            "s:job" => {
                let tracks = rows(&self.sessions.tracks);
                let options = if tracks.is_empty() {
                    &["llm"][..]
                } else {
                    &["whisper", "rewhisper", "llm"][..]
                }
                .iter()
                .map(|&k| (k.to_owned(), self.message(task_label(k)).to_owned()))
                .collect();
                let mut fields = vec![
                    labelled("Task", select("kind", self.get("kind"), options)),
                    caption("small", "Workspace worker · No managed AI allowance used."),
                    self.worker_signal(self.get("kind")),
                ];
                if self.get("kind") == "llm" {
                    fields.push(labelled(
                        "Prompt sent to the workspace worker’s configured model",
                        field("textarea", "prompt", self.get("prompt")),
                    ));
                } else {
                    fields.extend([
                        caption("small","The worker can access the complete recording even for a selected range."),
                        labelled("Recording",select("track",self.get("track"),tracks.iter().map(|v|{let t=s(v,"track");(t.into(),t.into())}).collect()).action("s:clear-diarise")),
                        labelled("Speech model",select("model",self.get("model"),opt(&["default","small","medium","turbo","large"]))),
                        indicator("diarise",self.message("Group voices for this job (diarisation)"),self.get("diarise")=="true").class("voice-group"),
                        caption("small","Anonymous suggestions only. Leave off for separate tracks or existing speaker labels."),
                    ]);
                    self.audio_range_fields(&mut fields);
                }
                self.worker_fields(&mut fields);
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
                    self.set("job-range", true);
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
                self.set("job-plan", true);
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
        if cmd.starts_with("review") && self.role() == "player" && self.can_copy_session() {
            self.review_action(cmd, arg);
            return;
        }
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
            "refresh" => self.refresh_jobs(),
            "job" => {
                let track = s(&self.sessions.tracks[0], "track").to_owned();
                self.open_session("s:job");
                self.set("job-version", self.job_version());
                self.set("kind", if track.is_empty() { "llm" } else { "whisper" });
                self.set("track", track);
                self.set("model", "default");
                self.set("compute", "any");
            }
            "job-range" | "job-plan"
                if self.modal == "s:job"
                    && self.get("awaiting-job") != "true"
                    && self.session_current() =>
            {
                self.set(cmd, self.get(cmd) != "true");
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
                    self.set("job-plan", true);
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
                let mut data = data;
                let data = if data["jobs"].is_array() {
                    self.sessions.recent_workers = data["recent"].take();
                    data["jobs"].take()
                } else {
                    self.sessions.recent_workers = Value::Null;
                    data
                };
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
                    self.refresh_jobs();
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
                self.refresh_jobs();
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
    fn worker_signal_is_task_specific_and_legacy_jobs_still_open() {
        let mut app = App {
            tab: "Jobs".into(),
            workspace: json!({"role":"gm"}),
            selected: json!({"id":"a/b","revision":"3"}),
            ..Default::default()
        };
        app.sessions_reply(
            "s:jobs",
            json!({"recent":["whisper"],"jobs":[{"kind":"whisper"}]}),
        );
        assert!(app.worker_signal("whisper").text.contains("checked in"));
        assert!(app.worker_signal("llm").text.contains("No recent worker"));
        assert_eq!(rows(&app.sessions.jobs).len(), 1);
        app.sessions_reply("s:jobs", json!([{"kind":"llm"}]));
        assert!(app.worker_signal("whisper").text.contains("unknown"));
        assert_eq!(app.sessions.jobs[0]["kind"], "llm");
    }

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
    fn job_options_collapse_without_changing_or_resending_the_request() {
        let mut app = App {
            tab: "Jobs".into(),
            workspace: json!({"role":"gm"}),
            selected: json!({"id":"coast/beacon","revision":3}),
            ..App::default()
        };
        app.sessions.tracks = json!([{"track":"mixed","upload_id":"take","size":1048576}]);
        app.sessions_action("s:job", "");
        let summaries = |app: &App| {
            app.job_modal()
                .children
                .last()
                .expect("draft")
                .children
                .iter()
                .filter(|n| n.has("disclosure") && !n.checked)
                .map(|n| n.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summaries(&app),
            [
                "Audio range · Full track · 1.0 MiB",
                "Any worker · As soon as available"
            ]
        );
        app.labels = crate::runtime::labels(&[json!("de")]);
        assert_eq!(
            summaries(&app),
            [
                "Audiobereich · Ganze Spur · 1.0 MiB",
                "Beliebiger Worker · Sobald verfügbar"
            ]
        );
        app.sessions_action("s:job-range", "");
        app.sessions_action("s:job-plan", "");
        assert!(summaries(&app).is_empty());
        app.set("start", 10);
        app.set("compute", "gpu");
        app.set("schedule", "2027-02-01T09:15");
        app.sessions_action("s:job-range", "");
        app.sessions_action("s:job-plan", "");
        assert!(app.effects.is_empty());
        app.sessions_action("s:submit", "");
        assert!(app.effects.is_empty());
        assert_eq!(app.get("job-range"), "true");
        app.set("end", "31.75");
        app.sessions_action("s:job-range", "");
        assert_eq!(
            summaries(&app),
            [
                "Audiobereich · 10–31.75 s",
                "GPU · 2027-02-01 09:15 Ortszeit"
            ]
        );
        app.sessions_action("s:submit", "");
        assert_eq!(app.effects.len(), 1);
        assert_eq!(app.effects[0]["kind"], "s:timestamp");
        let reply = json!({"operation":app.sessions.operation,"local":"2027-02-01T09:15","stamp":1_801_473_300_000_u64});
        app.sessions_action("s:scheduled", &reply.to_string());
        app.sessions_action("s:scheduled", &reply.to_string());
        assert_eq!(app.effects.len(), 2);
        assert_eq!(
            app.effects[1]["body"],
            json!({
                "kind":"whisper","version":3,"track":"mixed","upload_id":"take",
                "operation_id":app.sessions.operation, "start_ms":10000, "end_ms":31750,
                "compute":"gpu","not_before_ms":reply["stamp"]
            })
        );
        app.close();
        app.sessions_action("s:job", "");
        assert_eq!(summaries(&app).len(), 2);
        assert!(app.get("schedule").is_empty());
        app.set("kind", "llm");
        assert_eq!(summaries(&app), ["Zeitplan · Sobald verfügbar"]);
    }

    #[test]
    fn speech_windows_are_bounded_milliseconds() {
        assert_eq!(interval("", "30.05"), Some((0, 30050)));
        assert_eq!(interval("4", "4"), None);
        assert_eq!(interval("-1", "2"), None);
        assert_eq!(interval("0", "4294967.296"), None);
    }
}
