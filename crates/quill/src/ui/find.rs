//! Inline completions leave focus, normal typing and IME composition in Find.
use super::*;
use gpui::{ScrollStrategy, UniformListScrollHandle};
use quill_core::search::{KEYWORDS, Query, quote};

#[derive(Default)]
pub(super) struct Find {
    pub(super) applied: String,
    delay: Option<Task<()>>,
    options: Vec<(String, String)>,
    start: usize,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    markers: Option<MarkerOptions>,
}

// All Sessions may need hundreds of sidecars. Fetch once per field, then
// narrow the result locally while the user keeps typing.
struct MarkerOptions {
    campaign: Uuid,
    field: String,
    request: Uuid,
    names: Vec<String>,
}

// Work on the final unquoted term only. Completing a name must never replace a
// preceding condition or text to the right of the caret.
fn term(input: &str) -> Option<(&str, usize, &str)> {
    let mut start = 0;
    let mut grouped = None;
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in input.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if !quoted && (c.is_whitespace() || matches!(c, '(' | ')')) {
            if c == '(' {
                grouped = input[start..i].trim_start_matches('-').strip_suffix(':');
            } else if c == ')' {
                grouped = None;
            }
            start = i + c.len_utf8();
        }
    }
    let (field, value) = match grouped {
        Some(field) => (field, &input[start..]),
        None => input[start..].trim_start_matches('-').split_once(':')?,
    };
    if quoted || value.contains('"') {
        return None;
    }
    Some((field, input.len() - value.len(), value))
}

fn keywords() -> Vec<(String, String)> {
    KEYWORDS
        .iter()
        .map(|field| {
            let syntax = format!("{field}:");
            (syntax.clone(), syntax)
        })
        .collect()
}

fn completion(input: &str, start: usize, value: &str) -> Option<String> {
    if input.trim() == "?" {
        return Some(value.to_string());
    }
    let prefix = input.get(..start)?;
    // Keep an open list ready for another choice or its closing parenthesis.
    let separator = if prefix.ends_with(':') { "" } else { " " };
    Some(format!("{prefix}{value}{separator}"))
}

impl Desktop {
    fn load_marker_options(&mut self, field: &str, cx: &Context<Self>) {
        if self.session.is_some() || !matches!(field, "chapter" | "scene") {
            self.find.markers = None;
            return;
        }
        let (Some(campaign), Some(library), Some(data)) =
            (self.active, self.library(), self.transcript.as_ref())
        else {
            self.find.markers = None;
            return;
        };
        if self
            .find
            .markers
            .as_ref()
            .is_some_and(|m| m.campaign == campaign && m.field == field)
        {
            return;
        }
        let sessions: Vec<_> = data.sessions.iter().map(|s| s.id).collect();
        let request = Uuid::new_v4();
        self.find.markers = Some(MarkerOptions {
            campaign,
            field: field.to_owned(),
            request,
            names: Vec::new(),
        });
        let field = field.to_owned();
        let folder = library.folder;
        let worker = self.runtime.spawn_blocking(move || {
            quill_core::search::marker_names(&folder, &sessions, &field).unwrap_or_default()
        });
        cx.spawn(async move |view, cx| {
            let Ok(names) = worker.await else { return };
            let _ = view.update(cx, |v, cx| {
                if v.active == Some(campaign)
                    && v.session.is_none()
                    && let Some(markers) = v.find.markers.as_mut()
                    && markers.request == request
                {
                    markers.names = names;
                    v.find_changed(cx);
                }
            });
        })
        .detach();
    }

    fn values(&self, field: &str) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let mut add = |value: &str, label: &str| rows.push((value.to_owned(), label.to_owned()));
        match field {
            "concept" => {
                for terms in quill_core::search::CONCEPTS {
                    add(terms[0], terms[0]);
                }
            }
            "workspace" => {
                for name in [
                    "sessions",
                    "notebook",
                    "knowledge",
                    "references",
                    "foundry",
                    "comments",
                ] {
                    add(name, name);
                }
            }
            "speaker" | "actor" => {
                let mut names = BTreeMap::new();
                if field == "speaker" {
                    add("@speakers", tr("Campaign speakers"));
                    add("@gm", tr("GM"));
                    if let Some(c) = self.current_campaign() {
                        for name in &c.channel_members {
                            names.insert(name.to_lowercase(), name.as_str());
                        }
                    }
                } else {
                    add("@roster", tr("Default actors"));
                    add("@actors", tr("Current Actors"));
                    add("*", tr("Any assigned actor"));
                    for name in self.cast.iter().flat_map(|c| &c.actors).chain(
                        self.current_campaign()
                            .into_iter()
                            .flat_map(|c| c.default_actors.values()),
                    ) {
                        names.entry(name.to_lowercase()).or_insert(name.as_str());
                    }
                }
                for name in names.into_values() {
                    add(&quote(name), name);
                }
            }
            "tag" => {
                for tag in quill_core::classification::TAGS {
                    add(tag, tags::name(tag));
                }
            }
            "colour" | "color" => {
                for (i, label) in highlights::colours().iter().enumerate() {
                    let value = if i == 0 {
                        "theme".to_owned()
                    } else {
                        i.to_string()
                    };
                    add(&value, label);
                    if let Some(name) = i
                        .checked_sub(1)
                        .and_then(|n| self.highlight_view.categories.names.get(n))
                        .filter(|s| !s.is_empty())
                    {
                        add(&quote(name), name);
                    }
                }
            }
            "is" => {
                add("reviewed", tr("Reviewed"));
                add("unreviewed", tr("Unreviewed"));
                add("flagged", tr("Flagged"));
            }
            "has" => {
                add("highlight", tr("Highlights"));
                add("actor", tr("Actor"));
                add("tag", tr("Classification"));
                add("reference", tr("References"));
            }
            "source" => {
                add("microphone", tr("Microphone"));
                add("speaker", tr("Speaker"));
            }
            "session" => {
                for session in self.transcript.iter().flat_map(|t| &t.sessions) {
                    let name = session.label();
                    add(&quote(&name), &name);
                }
            }
            "reference" => {
                for doc in &self.references.documents {
                    add(&quote(&doc.title), &doc.title);
                }
            }
            "confidence" => {
                for value in ["<0.65", "<0.8", ">=0.9"] {
                    add(value, value);
                }
            }
            "before" | "after" => {
                let today = jiff::ZonedDateTime::now().date().to_string();
                add(&today, "YYYY-MM-DD");
            }
            "chapter" | "scene" => {
                let mut seen = BTreeSet::new();
                let cached = self
                    .find
                    .markers
                    .iter()
                    .flat_map(|m| &m.names)
                    .map(String::as_str);
                for name in self.chapters.marker_names(field).chain(cached) {
                    if seen.insert(name.to_lowercase()) {
                        add(&quote(name), name);
                    }
                }
            }
            _ => {}
        }
        rows
    }

    pub(super) fn find_changed(&mut self, cx: &mut Context<Self>) {
        self.find.delay = None;
        self.find.options.clear();
        self.find.selected = None;
        let input = self.search.read(cx).as_str();
        if input.trim() == "?" {
            self.find.start = 0;
            self.find.options = keywords();
            self.find.markers = None;
            self.find.scroll = UniformListScrollHandle::new();
            cx.notify();
            return;
        }
        if self.highlight_view.categories.resolve(input.trim()) == self.find.applied {
            cx.notify();
            return;
        }
        if input.trim().is_empty() {
            self.apply_find(cx);
            return;
        }
        if let Some((field, start, partial)) = term(input) {
            let partial = partial.to_lowercase();
            let field = field.to_lowercase();
            self.find.start = start;
            self.load_marker_options(&field, cx);
            self.find.options = self
                .values(&field)
                .into_iter()
                .filter(|(value, label)| {
                    value.to_lowercase().contains(&partial)
                        || label.to_lowercase().contains(&partial)
                })
                .collect();
            self.find.scroll = UniformListScrollHandle::new();
        } else {
            self.find.markers = None;
        }
        // Typing a partial filter should leave the last results in place.
        self.find.delay = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = view.update(cx, |v, cx| {
                let input = v.search.read(cx).as_str();
                let partial = term(input).is_some_and(|(_, _, value)| {
                    !v.find.options.is_empty()
                        && !v
                            .find
                            .options
                            .iter()
                            .any(|(key, _)| key.trim_matches('"').eq_ignore_ascii_case(value))
                });
                if !partial && Query::parse(&v.highlight_view.categories.resolve(input)).is_some() {
                    v.apply_find(cx);
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn apply_find(&mut self, cx: &mut Context<Self>) {
        self.find.delay = None;
        self.find.options.clear();
        self.find.markers = None;
        let value = self
            .highlight_view
            .categories
            .resolve(self.search.read(cx).as_str().trim());
        if value != "?" && value != self.find.applied {
            self.find.applied = value;
            self.find_result = None;
            self.selection = Default::default();
        }
        cx.notify();
    }

    pub(super) fn set_search(&mut self, value: &str, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.emplace(value, cx));
        self.apply_find(cx);
    }

    fn complete_find(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((value, _)) = self.find.options.get(index) else {
            return;
        };
        let input = self.search.read(cx).as_str();
        let Some(query) = completion(input, self.find.start, value) else {
            return;
        };
        let complete = Query::parse(&self.highlight_view.categories.resolve(&query)).is_some();
        self.search
            .update(cx, |f, cx| f.complete(query, window, cx));
        window.focus(&self.search.focus_handle(cx), cx);
        if complete {
            self.apply_find(cx);
        } else {
            self.find_changed(cx);
        }
    }

    fn offering(&self, window: &Window, cx: &Context<Self>) -> bool {
        !self.find.options.is_empty()
            && self.workspace == Workspace::Sessions
            && !self.review_visible()
            && self.page == Page::Transcript
            && self.dialog.is_none()
            && self.menu.is_none()
            && self.review_queue.is_none()
            && self.search.focus_handle(cx).is_focused(window)
            && self.search.read(cx).at_end(cx)
    }

    pub(super) fn dismiss_find(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.offering(window, cx) {
            return false;
        }
        self.find.options.clear();
        self.find.markers = None;
        self.find.delay = None;
        cx.notify();
        true
    }

    pub(super) fn accept_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(i) = self.find.selected
            && self.offering(window, cx)
        {
            self.complete_find(i, window, cx);
            return true;
        }
        false
    }

    pub(super) fn find_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.offering(window, cx) || event.keystroke.modifiers.modified() {
            return false;
        }
        let n = self.find.options.len();
        match event.keystroke.key.as_str() {
            "escape" => return self.dismiss_find(window, cx),
            "enter" => return self.accept_find(window, cx),
            "down" | "up" => {
                let next = if event.keystroke.key == "down" {
                    self.find.selected.map_or(0, |i| (i + 1) % n)
                } else {
                    (self.find.selected.unwrap_or(0) + n - 1) % n
                };
                self.find.selected = Some(next);
                self.find
                    .scroll
                    .scroll_to_item(next, ScrollStrategy::Nearest);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn find_suggestions(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::Deferred> {
        if !self.offering(window, cx) {
            return None;
        }
        let n = self.find.options.len();
        let list = gpui::uniform_list(
            "find-values",
            n,
            cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let (value, label) = v.find.options.get(i)?;
                        let active = v.find.selected == Some(i);
                        Some(
                            div()
                                .id(("find-option", i))
                                .role(Role::MenuItem)
                                .aria_selected(active)
                                .aria_label(if label == value {
                                    label.clone()
                                } else {
                                    format!("{label} {value}")
                                })
                                .h(px(26.))
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .rounded_sm()
                                .cursor_pointer()
                                .hover(|s| s.bg(color(BORDER)))
                                .when(active, |s| s.bg(color(SELECTED)))
                                .child(div().flex_1().truncate().child(label.clone()))
                                .when(!value.starts_with('"') && label != value, |s| {
                                    s.child(div().text_color(color(ACCENT)).child(value.clone()))
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |v, _, w, cx| {
                                        w.prevent_default();
                                        cx.stop_propagation();
                                        v.complete_find(i, w, cx);
                                    }),
                                ),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.find.scroll)
        .w_full()
        .h(px(26. * n.min(7) as f32));
        Some(gpui::deferred(
            card()
                .absolute()
                .top(px(28.))
                .left_0()
                .w(px(290.))
                .p_1()
                .occlude()
                .shadow_lg()
                .child(list),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completions_preserve_groups_and_ignore_quoted_text() {
        assert_eq!(term("(tag:ic OR -actor:@ro"), Some(("actor", 18, "@ro")));
        assert_eq!(term("speaker:"), Some(("speaker", 8, "")));
        assert!(term(r#"actor:"Captain Lark""#).is_none());
        assert!(term(r#""an actor:"#).is_none());
        assert!(term("actor:One ").is_none());
    }
    #[test]
    fn question_mark_offers_only_keyword_stems_then_value_completions() {
        let options = keywords();
        assert_eq!(options.len(), KEYWORDS.len());
        for (value, _) in options {
            let input = completion("  ? ", 0, &value).expect("replace question mark");
            let (field, at, partial) = term(&input).expect("keyword stem");
            assert!(KEYWORDS.contains(&field));
            assert_eq!(at, input.len());
            assert!(partial.is_empty());
            assert!(Query::parse(&input).is_none(), "{input}");
        }
        assert_eq!(completion("?", 0, "source:").as_deref(), Some("source:"));
        assert_eq!(
            completion("source:", 7, "speaker").as_deref(),
            Some("source:speaker")
        );
        assert!(term(r#""?""#).is_none());
    }

    #[test]
    fn grouped_completions_keep_previous_values_and_leave_room_for_more() {
        for (input, keyword, partial, choice, expected) in [
            ("-tag:(ic oo", "tag", "oo", "ooc", "-tag:(ic ooc "),
            (
                "speaker:(@gm OR ",
                "speaker",
                "",
                r#""Robin Lee""#,
                r#"speaker:(@gm OR "Robin Lee" "#,
            ),
            (
                r#"actor:("The (Captain)" D"#,
                "actor",
                "D",
                r#""Dorian""#,
                r#"actor:("The (Captain)" "Dorian" "#,
            ),
            (
                r#"scene:("湾" 海"#,
                "scene",
                "海",
                r#""海岸""#,
                r#"scene:("湾" "海岸" "#,
            ),
        ] {
            let (field, offset, value) = term(input).expect("grouped term");
            assert_eq!((field, value), (keyword, partial));
            let selection = completion(input, offset, choice).expect("valid boundary");
            assert_eq!(selection, expected);
            assert_eq!(term(&selection), Some((keyword, selection.len(), "")));
            assert!(Query::parse(&selection).is_none());
            let closed = format!("{selection})");
            assert!(Query::parse(&closed).is_some(), "{closed}");
            assert!(term(&closed).is_none());
        }
        assert!(term(r#"session:("Unfinished"#).is_none());
        assert_eq!(term("tag:(ic ooc) actor:"), Some(("actor", 19, "")));
    }
}
