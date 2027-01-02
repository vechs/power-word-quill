//! Revision-bound annotations and explicit, permission-revalidated downloads.
use super::*;
use quill_design::transcript::ExportInventory;

fn inventory(lines: &[Value]) -> ExportInventory {
    ExportInventory::count(
        lines
            .iter()
            .map(|l| (s(l, "text"), l["recording_offset_ms"].as_u64())),
    )
}

impl App {
    fn export_current(&self) -> bool {
        !self.demo && self.can_copy_session() && !self.campaign_paused() && self.session_current()
    }

    fn export_available(&self) -> bool {
        self.export_current()
            && self
                .sessions
                .export
                .preview(self.get("format"))
                .is_some_and(|(n, _)| n > 0)
    }

    fn export_summary(&self) -> Node {
        let (included, omitted) = self
            .sessions
            .export
            .preview(self.get("format"))
            .unwrap_or_default();
        row(vec![
            text(
                "strong",
                format!("{} · {included}", self.message("Included")),
            ),
            text(
                "small",
                format!("{} · {omitted}", self.message("Not included")),
            ),
        ])
    }

    pub(super) fn annotation_modal(&self) -> Node {
        match self.modal.as_str() {
            "s:export" if !self.export_current() => sheet(
                "Export transcript",
                vec![caption(
                    "p",
                    "Export unavailable. Refresh the session to check access.",
                )],
            ),
            "s:export" => sheet(
                "Export transcript",
                vec![
                    labelled(
                        "File format",
                        select(
                            "format",
                            self.get("format"),
                            [
                                ("txt", "Plain text (.txt)"),
                                ("md", "Markdown (.md)"),
                                ("html", "Printable HTML (.html)"),
                                ("vtt", "WebVTT (.vtt)"),
                                ("csv", "Spreadsheet (.csv)"),
                                ("srt", "Subtitles (.srt)"),
                            ]
                            .map(|(key, title)| (key.to_owned(), title.to_owned()))
                            .to_vec(),
                        ),
                    ),
                    self.export_summary(),
                    caption(
                        "p",
                        match self.get("format") {
                            "csv" => {
                                "All entries with dialogue, speakers, actors, times, classifications and sources."
                            }
                            "html" => {
                                "Open the downloaded file to search, print or save as PDF. Audio stays on the server."
                            }
                            "srt" | "vtt" => {
                                "Only lines with recording times. Includes dialogue, speakers and actors."
                            }
                            _ => "All dialogue, speakers, actors and timestamps in reading order.",
                        },
                    ),
                    caption(
                        "small",
                        "Includes entries hidden by filters. Check for private dialogue before sharing. Highlights and notes stay out of the file.",
                    ),
                    caption(
                        "small",
                        "Audio is excluded. Export a PCM WAV selection in the player or open the original session in PWQ Desktop for chapter exports.",
                    ),
                    command("Download", "s:download")
                        .class("primary")
                        .disabled(!self.export_available()),
                ],
            ),
            "s:delete-marker" => sheet("Remove marker?", vec![command("Remove", "s:mark-delete")]),
            "s:marker" => {
                let mut children = vec![
                    labelled("Title", field("textinput", "title", self.get("title"))),
                    labelled(
                        "Type",
                        select("kind", self.get("kind"), opt(&["chapter", "scene", "flag"]))
                            .disabled(!self.get("entry").is_empty()),
                    ),
                ];
                if self.get("kind") == "flag" {
                    let mut opts = vec![("".into(), "Unassigned".into())];
                    if let Some(reviewers) = self.sessions.markers["reviewers"].as_object() {
                        opts.extend(
                            reviewers
                                .iter()
                                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().into())),
                        );
                    }
                    children.push(labelled(
                        "Reviewer",
                        select("assignee", self.get("assignee"), opts),
                    ));
                    children.push(indicator(
                        "resolved",
                        "Reviewed",
                        self.get("resolved") == "true",
                    ));
                }
                children.push(command("Save", "s:mark-save").class("primary"));
                sheet("Session marker", children)
            }
            _ => {
                let markers = arr(&self.sessions.markers, "annotations");
                let mut entries = vec![];
                for (i, line) in arr(&self.transcript, "lines").iter().enumerate() {
                    for (j, entry) in markers
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| v["line"] == line["id"])
                    {
                        let status = if entry["resolved"] == true {
                            "Reviewed"
                        } else {
                            s(entry, "kind")
                        };
                        entries.push(row(vec![
                            button(
                                format!("{} · {} · {}", s(line, "time"), status, s(entry, "title")),
                                format!("s:jump:{i}"),
                            ),
                            command("Edit", format!("s:marker:{i}:{j}")).glyph("edit"),
                            command("Remove", format!("s:delete-marker:{i}:{j}")).glyph("delete"),
                        ]));
                    }
                }
                if entries.is_empty() {
                    let lines = arr(&self.transcript, "lines");
                    if lines.is_empty() {
                        entries.push(caption(
                            "p",
                            "Add dialogue before marking chapters or scenes.",
                        ));
                    } else {
                        entries.push(caption("p", "No markers yet."));
                        if !self.demo
                            && !self.campaign_paused()
                            && self.can_edit_session()
                            && self.session_current()
                            && self.sessions.markers["version"] == self.transcript["version"]
                        {
                            entries.push(caption("p","Choose Marker beside a transcript line to start a chapter or scene, or flag it for review."));
                            if lines[0]["id"].is_string() {
                                entries.push(
                                    command("Mark first line", "s:marker:0").glyph("bookmark"),
                                );
                            }
                        }
                    }
                }
                sheet("Chapters & review", entries)
            }
        }
    }

    pub(super) fn annotation_action(&mut self, cmd: &str, index: usize, entry: Option<usize>) {
        if self.demo {
            return;
        }
        if cmd == "export" && self.can_copy_session() && !self.campaign_paused() {
            self.sessions.export = inventory(arr(&self.transcript, "lines"));
            self.open_session("s:export");
            self.set("format", "txt");
            return;
        }
        if cmd == "download" && self.modal == "s:export" && self.export_available() {
            self.sessions.operation = self.uid();
            self.session_get(&self.export_tag(), "");
            return;
        }
        if self.sessions.markers["version"] != self.transcript["version"]
            || !self.can_edit_session()
            || self.campaign_paused()
            || (self.modal == "s:annotations" && !self.session_current())
        {
            return;
        }
        match cmd {
            "annotations" => self.open_session("s:annotations"),
            "marker" | "delete-marker" => {
                let id = s(&self.transcript["lines"][index], "id").to_owned();
                if id.is_empty() {
                    return;
                }
                self.open_session(&format!("s:{cmd}"));
                self.set("line", id);
                self.set("kind", "chapter");
                if let Some(i) = entry {
                    let mark = self.sessions.markers["annotations"][i].clone();
                    self.set("entry", i);
                    for key in ["title", "kind", "assignee"] {
                        self.set(key, s(&mark, key));
                    }
                    self.set("resolved", mark["resolved"] == true);
                }
            }
            "mark-save" | "mark-delete" if self.session_current() => {
                let revision = self
                    .get("entry")
                    .parse::<usize>()
                    .ok()
                    .map(|i| &self.sessions.markers["annotations"][i]["revision"]);
                let flag = self.get("kind") == "flag";
                let assignee = self.get("assignee");
                let mut change = json!({"line":self.get("line"),"kind":self.get("kind"),"base":self.sessions.revision,"revision":revision});
                if cmd == "mark-delete" {
                    change["remove"] = json!(true);
                } else {
                    change["title"] = json!(self.get("title").trim());
                    change["resolved"] = json!(flag && self.get("resolved") == "true");
                    change["assignee"] = json!((flag && !assignee.is_empty()).then_some(assignee));
                }
                self.request(
                    "s:marked",
                    "PUT",
                    &format!("{}/annotations", self.session_path()),
                    change,
                );
            }
            _ => {}
        }
    }
    pub(super) fn export_tag(&self) -> String {
        format!("s:file:{}:{}", self.sessions.operation, self.get("format"))
    }

    pub(super) fn download_transcript(&mut self, data: &Value) {
        if !self.export_available()
            || self.modal != "s:export"
            || inventory(arr(data, "lines")) != self.sessions.export
            || data["id"] != self.transcript["id"]
            || data["version"] != self.sessions.revision
        {
            return;
        }
        let ext = self.get("format");
        let lines = arr(data, "lines");
        let body = match ext {
            "csv" => csv(lines),
            "srt" | "vtt" => subtitles(lines, ext == "vtt"),
            "html" | "md" => document(lines, ext == "html"),
            "txt" => lines
                .iter()
                .map(|l| format!("[{}] {}: {}\n", s(l, "time"), who(l), s(l, "text")))
                .collect(),
            _ => return,
        };
        if body.is_empty() {
            self.notice = "No dialogue with recording times.".into();
            return;
        }
        self.effect(json!({"kind":"s:download","ext":ext,"data":body}));
        self.close();
    }
}

fn csv(lines: &[Value]) -> String {
    let keys = [
        "time",
        "recording_offset_ms",
        "duration_ms",
        "speaker",
        "actor",
        "tag",
        "source",
        "text",
    ];
    let mut output = keys.join(",") + "\r\n";
    for line in lines {
        for (i, key) in keys.iter().enumerate() {
            if i > 0 {
                output.push(',');
            }
            let cell = if line[key].is_number() {
                line[key].to_string()
            } else {
                s(line, key).to_owned()
            };
            output.push('"');
            if cell.starts_with(['\r', '\n', '\t'])
                || cell
                    .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                    .starts_with(['=', '+', '-', '@'])
            {
                output.push('\'');
            }
            output.push_str(&cell.replace('"', "\"\""));
            output.push('"');
        }
        output.push_str("\r\n");
    }
    output
}

// Only encode into text nodes. The standalone document requires no scripts,
// resources, origin, authentication state or connection back to PWQ.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn document(lines: &[Value], html: bool) -> String {
    let mut body = if html {
        String::from(concat!(
            "<!doctype html><html lang=en><meta charset=utf-8>",
            "<meta http-equiv=Content-Security-Policy content=\"default-src 'none'; style-src 'unsafe-inline'\">",
            "<meta name=viewport content=\"width=device-width,initial-scale=1\">",
            "<title>PWQ transcript</title><style>body{font:1.1rem/1.55 system-ui;max-width:68ch;margin:auto;padding:1rem}",
            "p{overflow-wrap:anywhere;break-inside:avoid}strong{display:block}small{font-variant-numeric:tabular-nums}",
            "@media print{body{padding:0;font-size:11pt}}</style><main><h1>Transcript</h1>"
        ))
    } else {
        String::from("# Transcript\n\n")
    };
    let literal = |text: &str| {
        let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if html {
            return escaped(&plain);
        }
        let mut out = String::new();
        for c in plain.chars() {
            if c.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    for line in lines {
        let time = literal(s(line, "time"));
        let name = literal(&who(line));
        let speech = literal(s(line, "text"));
        if html {
            body.push_str(&format!(
                "<p><strong><small>{time}</small> {name}</strong>{speech}</p>"
            ));
        } else {
            body.push_str(&format!("**{time} {name}** {speech}\n\n"));
        }
    }
    if html {
        body.push_str("</main></html>");
    }
    body
}

fn subtitles(lines: &[Value], web: bool) -> String {
    let separator = if web { '.' } else { ',' };
    let stamp = |ms: u64| {
        format!(
            "{:02}:{:02}:{:02}{separator}{:03}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    let mut timed: Vec<_> = lines
        .iter()
        .filter_map(|l| {
            Some((
                ExportInventory::cue(s(l, "text"), l["recording_offset_ms"].as_u64())?,
                l,
            ))
        })
        .collect();
    timed.sort_by_key(|(start, _)| *start);
    let header = if web && !timed.is_empty() {
        "WEBVTT\n\n"
    } else {
        ""
    };
    let cues: String = timed
        .iter()
        .enumerate()
        .map(|(i, (start, l))| {
            let duration = l["duration_ms"].as_u64().filter(|n| *n > 0).unwrap_or(2000);
            let line = escaped(&format!("{}: {}", who(l), s(l, "text"))).replace(['\r', '\n'], " ");
            format!(
                "{}\n{} --> {}\n{}\n\n",
                i + 1,
                stamp(*start),
                stamp(start.saturating_add(duration)),
                line
            )
        })
        .collect();
    header.to_owned() + &cues
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_preview_and_download_use_the_same_grant_revision_and_cues() {
        for compact in [true, false] {
            let mut app = App {
                compact,
                selected: json!({"id":"c/s","access":{"copy":true}}),
                transcript: json!({"id":"c/s","version":3,"lines":[{"text":"untimed"},{"text":"   ","recording_offset_ms":1}]}),
                tab: "Transcript".into(),
                ..Default::default()
            };
            app.sessions_action("s:export", "");
            app.set("format", "vtt");
            assert!(format!("{:?}", app.annotation_modal()).contains("Not included · 2"));
            assert!(!app.export_available());
            app.sessions_action("s:download", "");
            assert!(app.effects.is_empty());
            app.set("format", "txt");
            assert!(app.export_available());
            let snapshot = app.transcript.clone();
            app.selected["access"]["copy"] = json!(false);
            assert!(!format!("{:?}", app.annotation_modal()).contains("Not included"));
            app.download_transcript(&snapshot);
            assert!(app.effects.is_empty());
            app.selected["access"]["copy"] = json!(true);
            app.download_transcript(&json!({"id":"c/s","version":3,"lines":[]}));
            assert!(app.effects.is_empty());
            let tag = app.export_tag();
            app.set("format", "md");
            app.sessions_reply(&tag, snapshot.clone());
            assert!(app.effects.is_empty());
            app.set("format", "txt");
            app.sessions_reply(&tag, snapshot);
            assert_eq!(app.effects[0]["kind"], "s:download");
        }
    }

    #[test]
    fn export_escapes_csv_formulas_and_skips_untimed_subtitles() {
        let input = json!([{"text":" =SUM(4)"},{"text":"<hello>","recording_offset_ms":1}]);
        assert!(csv(rows(&input)).contains("' =SUM(4)"));
        let timed = subtitles(rows(&input), false);
        assert!(!timed.contains("SUM"));
        assert!(timed.contains("00:00:00,001 --> 00:00:02,001"));
        assert!(timed.contains("&lt;hello&gt;"));
    }

    #[test]
    fn portable_exports_keep_dialogue_literal_and_annotations_private() {
        let input = json!([{"time":"00:12","speaker":"<img>","text":"<script> &\n![x](url)","notes":["private"],"recording_offset_ms":101}]);
        let lines = rows(&input);
        let html = document(lines, true);
        assert!(html.contains("&lt;script&gt; &amp;"));
        assert!(!html.contains("<img>"));
        let md = document(lines, false);
        assert!(md.contains(r"\!\[x\]\(url\)"));
        let vtt = subtitles(lines, true);
        assert!(vtt.starts_with("WEBVTT\n\n1\n00:00:00.101 --> 00:00:02.101"));
        assert!(subtitles(&[], true).is_empty());
        for output in [html, md, vtt] {
            assert!(!output.contains("private"));
        }
    }
    #[test]
    fn new_marker_shortcut_opens_a_draft_on_the_first_line_only_with_current_grants() {
        let mut app = App {
            workspace: json!({"role":"editor"}),
            selected: json!({"id":"coast/light","access":{"edit":true}}),
            transcript: json!({"version":1,"lines":[{"id":"a"},{"id":"b"}]}),
            tab: "Transcript".into(),
            ..Default::default()
        };
        app.sessions.markers = json!({"version":1,"annotations":[]});
        app.sessions_action("s:annotations", "");
        fn first_line(node: &Node) -> bool {
            node.action == "s:marker:0" || node.children.iter().any(first_line)
        }
        let available = |app: &App| first_line(&app.annotation_modal());
        assert!(available(&app));
        app.selected["access"]["edit"] = json!(false);
        assert!(!available(&app));
        app.sessions_action("s:marker:0", "");
        assert!(app.get("line").is_empty());
        app.selected["access"]["edit"] = json!(true);
        app.transcript["version"] = json!(2);
        app.sessions.markers["version"] = json!(2);
        assert!(!available(&app));
        app.sessions_action("s:marker:0", "");
        assert!(app.get("line").is_empty());
        app.close();
        app.sessions_action("s:annotations", "");
        app.sessions_action("s:marker:0", "");
        assert_eq!(app.get("line"), "a");
        assert_eq!(app.get("kind"), "chapter");
        assert!(app.effects.iter().all(|e| e["method"] != "POST"));
    }
}
