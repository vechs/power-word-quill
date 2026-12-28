//! Revision-bound annotations and explicit, permission-revalidated downloads.
use super::*;
impl App {
    pub(super) fn annotation_modal(&self) -> Node {
        match self.modal.as_str() {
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
                                ("csv", "Spreadsheet (.csv)"),
                                ("srt", "Subtitles (.srt)"),
                            ]
                            .map(|(key, title)| (key.to_owned(), title.to_owned()))
                            .to_vec(),
                        ),
                    ),
                    caption(
                        "p",
                        match self.get("format") {
                            "csv" => {
                                "All entries with dialogue, speakers, actors, times, classifications and sources."
                            }
                            "srt" => {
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
                        "For PDF, Markdown, HTML, WebVTT or audio, open the original session in PWQ Desktop and choose Export.",
                    ),
                    command("Download", "s:download").class("primary"),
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
                    entries.push(caption("p", "No markers yet."));
                }
                sheet("Chapters & review", entries)
            }
        }
    }

    pub(super) fn annotation_action(&mut self, cmd: &str, index: usize, entry: Option<usize>) {
        if self.demo {
            return;
        }
        if cmd == "export" && self.can_copy_session() {
            self.open_session("s:export");
            self.set("format", "txt");
            return;
        }
        if cmd == "download"
            && self.modal == "s:export"
            && self.can_copy_session()
            && self.session_current()
        {
            self.session_get("s:file", "");
            return;
        }
        if self.sessions.markers["version"] != self.transcript["version"]
            || !self.can_edit_session()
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
    pub(super) fn download_transcript(&mut self, data: &Value) {
        if !self.can_copy_session()
            || !self.session_current()
            || self.modal != "s:export"
            || data["id"] != self.transcript["id"]
            || data["version"] != self.sessions.revision
        {
            return;
        }
        let ext = self.get("format");
        let lines = arr(data, "lines");
        let body = match ext {
            "csv" => csv(lines),
            "srt" => subtitles(lines),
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

fn subtitles(lines: &[Value]) -> String {
    let stamp = |ms: u64| {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    let mut timed: Vec<_> = lines
        .iter()
        .filter(|l| !s(l, "text").trim().is_empty())
        .filter_map(|l| Some((l["recording_offset_ms"].as_u64()?, l)))
        .collect();
    timed.sort_by_key(|(start, _)| *start);
    timed
        .iter()
        .enumerate()
        .map(|(i, (start, l))| {
            let duration = l["duration_ms"].as_u64().filter(|n| *n > 0).unwrap_or(2000);
            let line = format!("{}: {}", who(l), s(l, "text"))
                .replace(['\r', '\n'], " ")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            format!(
                "{}\n{} --> {}\n{}\n\n",
                i + 1,
                stamp(*start),
                stamp(start.saturating_add(duration)),
                line
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_escapes_csv_formulas_and_skips_untimed_subtitles() {
        let input = json!([{"text":" =SUM(4)"},{"text":"<hello>","recording_offset_ms":1}]);
        assert!(csv(rows(&input)).contains("' =SUM(4)"));
        let timed = subtitles(rows(&input));
        assert!(!timed.contains("SUM"));
        assert!(timed.contains("00:00:00,001 --> 00:00:02,001"));
        assert!(timed.contains("&lt;hello&gt;"));
    }
}
