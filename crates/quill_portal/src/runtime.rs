//! Rust host contract. Only effect arguments and results cross the platform
//! boundary. Action handles are valid only for the current set of controls.
use super::*;
mod refresh;
mod turns;
use std::collections::BTreeMap;
#[derive(Default)]
struct Binding {
    action: String,
    key: String,
    kind: String,
    checked: bool,
}
/// A single authenticated or disposable application, independent of its view.
#[derive(Default)]
pub struct Controller {
    app: App,
    languages: Vec<Value>,
    locale: String,
    sequence: u32,
    previous: HashMap<String, u32>,
    bindings: HashMap<u32, Binding>,
    pending: BTreeMap<u32, Value>,
    primary: String,
    search_focus: Option<u32>,
    context: (u64, u64),
    remembered: (String, String),
    refresh: refresh::Refresh,
    turns: turns::Turns,
}
impl std::fmt::Debug for Controller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Controller")
            .field("demo", &self.app.demo)
            .finish_non_exhaustive()
    }
}
// Reuse the server catalogues and match browser language preference order.
// Keep only the active language, and avoid parsing for the English default.
pub(super) fn labels(languages: &[Value]) -> Value {
    for code in languages.iter().filter_map(Value::as_str) {
        let code = code
            .split('-')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let key = match code.as_str() {
            "en" => break,
            "zh" => "zh-CN",
            "de" | "es" | "fr" | "ja" | "ko" => &code,
            _ => continue,
        };
        let mut catalog: Value =
            serde_json::from_str(include_str!("../../quill_server/web/messages.json"))
                .expect("validated language catalogues");
        return catalog[key].take();
    }
    Value::Null
}
impl Controller {
    /// Construct one host. A demo never reads an authenticated server session.
    pub fn start(boot: Value) -> Self {
        let mut this = Self {
            app: App {
                labels: labels(arr(&boot, "languages")),
                ..App::default()
            },
            languages: arr(&boot, "languages").to_vec(),
            ..Self::default()
        };
        if let Ok(pair) = serde_json::from_value(boot["deviceZoom"].clone()) {
            this.app.zoom = accounts::preferences::DeviceZoom::safe(pair);
        }
        if boot["authenticated"] == true || boot["demo"] == true {
            this.app.graph_bookmarks.load(&boot["graphBookmarks"]);
            this.app
                .graph_bookmarks
                .load_positions(&boot["graphPositions"]);
        }
        this.app.compact = boot["compact"] == true;
        this.app.demo = boot["demo"] == true;
        if !this.app.demo {
            this.app.connection.restore(&boot["paused"]);
        }
        if s(&boot, "mic").is_empty() && s(&boot, "invite").is_empty() && boot["account"] != true {
            this.app.initial_route = s(&boot, "route").into();
        }
        if this.app.demo {
            this.app.tour.slot = boot["slot"].as_i64().unwrap_or_default();
            this.app.tour.clock = s(&boot, "clock").into();
            if boot["saved"]["slot"] == this.app.tour.slot
                && boot["saved"]["data"]["lines"].is_array()
            {
                this.app.tour.data = boot["saved"]["data"].clone();
                this.app.enter_demo();
            } else if boot["auto"] == true {
                this.app.enter_demo();
            }
        }
        this.app.accounts_start(boot);
        this
    }
    /// Authenticated display settings with bounded defaults for missing or legacy profiles.
    pub fn preferences(&self) -> quill_design::preferences::Preferences {
        accounts::preferences::decode(&self.app.profile)
    }
    /// Resolve a valid custom ink after an edit without rebuilding the open
    /// native picker. A partial hexadecimal value leaves its last sample visible.
    pub fn preview_ink(&self, id: u32) -> Option<(quill_design::Palette, String)> {
        let binding = self.bindings.get(&id)?;
        let index = binding.key.strip_prefix("rgb")?.parse::<usize>().ok()?;
        let ink = quill_design::parse_hex(self.app.get(&binding.key))?;
        let mut draft = self.app.theme_draft();
        draft.light = index >= draft.custom[0].len();
        Some((draft.palette(), format!("#{ink:06x}")))
    }
    /// Device-specific interface and transcript text percentages.
    pub fn zoom(&self) -> [u16; 2] {
        self.app.zoom.0
    }
    /// Update host time for demo comment timestamps.
    pub fn time(&mut self, now: &str) {
        now.clone_into(&mut self.app.now);
    }
    /// Keep the countdown available for subsequent full paints.
    pub fn clock(&mut self, label: &str) {
        label.clone_into(&mut self.app.tour.clock);
    }
    /// Get the live view and discard actions for removed controls.
    pub fn view(&mut self) -> Node {
        let prefs = self.preferences();
        if self.locale != prefs.language {
            self.locale = prefs.language;
            self.app.labels = if self.locale.is_empty() {
                labels(&self.languages)
            } else {
                labels(&[json!(self.locale)])
            };
        }
        self.app.resolve_feed_jump();
        self.app.connection.measure(
            self.pending.values(),
            &self.app.workspace,
            &self.app.selected,
        );
        let mut root = self.app.view();
        root.value = if self.locale.is_empty() {
            self.languages
                .iter()
                .filter_map(Value::as_str)
                .map(|v| v.split('-').next().unwrap_or(""))
                .find(|v| matches!(*v, "en" | "de" | "fr" | "es" | "ja" | "ko" | "zh"))
                .unwrap_or("en")
                .to_owned()
        } else {
            self.locale.clone()
        };
        // A deep link must not be replaced by the transient Home page while
        // loading grants, or while fetching the editable Preferences profile.
        root.route = if !self.app.initial_route.is_empty() {
            ""
        } else if self.pending.values().any(|e| {
            e["tag"] == "a:preferences"
                && e["generation"] == self.app.generation
                && e["form_epoch"] == self.app.form_epoch
        }) {
            "preferences"
        } else {
            self.app.current_route()
        };
        root.route_scope = self.app.route_scope;
        let context = (self.app.generation, self.app.form_epoch);
        self.turns.reset(context != self.context);
        if context != self.context {
            self.previous.clear();
            self.context = context;
        }
        let mut next = HashMap::new();
        self.bindings.clear();
        self.primary.clear();
        let mut focus = 0;
        self.bind(&mut root, &mut next, &mut focus);
        root.focus = self
            .turns
            .edge_focus()
            .or_else(|| self.search_focus.take())
            .filter(|id| self.bindings.contains_key(id))
            .unwrap_or(focus);
        self.app.accounts.focus_preferences = None;
        if focus != 0 {
            self.app.sessions.focus_offset = None;
        }
        self.previous = next;
        root
    }
    fn bind(&mut self, n: &mut Node, next: &mut HashMap<String, u32>, focus: &mut u32) {
        let mut name = format!("{}|{}|{}", n.kind, n.key, n.action);
        if n.key.is_empty() && n.action.is_empty() {
            name.push_str(&next.len().to_string());
        }
        if next.contains_key(&name) {
            name.push_str(&format!("|{}", next.len()));
        }
        let id = self.previous.remove(&name).unwrap_or_else(|| {
            self.sequence += 1;
            self.sequence
        });
        next.insert(name, id);
        n.id = id;
        if let Some(key) = n.message
            && let Some(label) = self.app.labels[key].as_str()
        {
            label.clone_into(&mut n.text);
        }
        if n.message == Some("Home") && n.action == "tab:Home" {
            // The shared Home message names a physical keyboard key.
            self.app.labels["Campaign home"]
                .as_str()
                .unwrap_or("Home")
                .clone_into(&mut n.text);
        }
        if (n.kind == "search" || n.kind == "button" && n.message.is_some())
            && let Some(label) = self.app.labels[n.hint.as_str()].as_str()
        {
            label.clone_into(&mut n.hint);
        }
        if n.action == "x:status" && !n.hint.is_empty() {
            n.hint = format!("{} · {}", n.hint, n.text);
        }
        if n.has("swatch") {
            n.hint = format!("{} · {}", n.text, n.value);
            n.text.clear();
        } else if n.has("swatch-reset") {
            let theme = self.app.labels[n.hint.as_str()].as_str().unwrap_or(&n.hint);
            n.hint = format!("{} · {theme}", n.text);
        } else if n.has("swatch-grid")
            && let Some(label) = self.app.labels[n.hint.as_str()].as_str()
        {
            label.clone_into(&mut n.hint);
        }
        // These choice sets have fixed labels. Reader, relation and
        // citation choices can contain arbitrary names and stay untranslated.
        if n.kind == "select"
            && matches!(
                n.key.as_str(),
                "k:group"
                    | "journal-status"
                    | "n:kind"
                    | "n:visibility"
                    | "visibility"
                    | "vision"
                    | "light"
                    | "language"
            )
        {
            for choice in &mut n.options {
                if let Some(label) = self.app.labels[choice.label.as_str()].as_str() {
                    label.clone_into(&mut choice.label);
                }
            }
        }
        if n.key == "username" && std::mem::take(&mut self.app.accounts.focus_login) {
            n.focused = true;
        }
        if n.kind == "textinput" {
            self.turns.bind(n);
        }
        if n.focused {
            *focus = id;
        }
        if n.kind == "password" {
            n.value.clear();
            n.checked = !self.app.get(&n.key).is_empty();
        }
        if n.kind == "file" {
            n.text = n.hint.clone();
        }
        if !n.disabled && !n.readonly {
            if n.kind == "button" && n.has("primary") && self.primary.is_empty() {
                self.primary.clone_from(&n.action);
            }
            if !n.action.is_empty() || !n.key.is_empty() {
                self.bindings.insert(
                    id,
                    Binding {
                        action: n.action.clone(),
                        key: n.key.clone(),
                        kind: n.kind.clone(),
                        checked: n.checked,
                    },
                );
            }
        }
        for child in &mut n.children {
            self.bind(child, next, focus);
        }
        if n.has("turn") {
            self.turns.bind(n);
        }
    }
    fn search_id(&self, key: &str) -> Option<u32> {
        self.bindings
            .iter()
            .filter(|(_, b)| b.kind == "search" && (b.key == key || b.key == "filter"))
            .min_by_key(|(_, b)| b.key != key)
            .map(|(&id, _)| id)
    }
    /// Activate only enabled commands in the current authorised control tree.
    pub fn shortcut(&mut self, key: &str) -> bool {
        self.shortcut_at(key, 0, 0.)
    }
    /// Handle a keyboard command at the leading visible turn, using host milliseconds.
    pub fn shortcut_at(&mut self, key: &str, anchor: u32, now: f64) -> bool {
        let chord = self.turns.chord.take();
        if !self.app.logged_in
            || !self.app.modal.is_empty()
            || self.app.accounts.menu
            || self.app.tab == "Preferences"
            || self.app.wizard_guard()
            || self.app.accounts.saving.is_some()
            || self.context != (self.app.generation, self.app.form_epoch)
        {
            return false;
        }
        if key == "Mod+K" {
            self.app.action("x:jump", "");
            return true;
        }
        if let Some((row, start, version)) = chord
            && (0.0..=1000.).contains(&(now - start))
            && let Ok(n @ 1..=6) = key.parse::<usize>()
        {
            if row == anchor
                && self.app.tab == "Transcript"
                && self.app.transcript["version"] == version
                && let Some((_, Some(index))) = self.turns.rows.iter().find(|x| x.0 == row)
            {
                let action = format!("s:classify:{index}:{}", n - 1);
                if self.bindings.values().any(|b| b.action == action) {
                    self.app.sessions_action(&action, "");
                }
            }
            return true;
        }
        let key = if key == " " { "Space" } else { key };
        let Some(index) = self.preferences().hotkeys.iter().position(|pair| {
            pair.iter()
                .any(|k| !k.is_empty() && k.eq_ignore_ascii_case(key))
        }) else {
            return false;
        };
        const ACTIONS: [&str; quill_design::preferences::SHORTCUTS.len()] = [
            "s:toggle",
            "s:back",
            "s:forward",
            "s:tools:toggle",
            "find",
            "s:queue",
            "tab:Transcript",
            "tab:Notebook",
            "tab:Knowledge",
            "tab:Foundry",
            "tab:Board",
            "tab:Graph",
            "tab:Timeline",
            "a:preferences",
            "turn:speaker",
            "turn:actor",
            "turn:tag",
            "turn:previous",
            "turn:next",
        ];
        let action = ACTIONS[index];
        if let Some(command) = action.strip_prefix("turn:") {
            return self.turn_shortcut(command, anchor, now);
        }
        if action.strip_prefix("tab:") == Some(self.app.tab.as_str()) {
            return false;
        }
        if action == "find" {
            // Prefer the page search to the session drawer's filter.
            let key = match self.app.tab.as_str() {
                "Transcript" | "Foundry" => "session-filter",
                "Knowledge" | "Board" | "Graph" | "Timeline" | "Prepare" => "k:query",
                "Notebook" => "n:filter",
                "Collections" => "c:filter",
                "Settings" => "device-search",
                "Home" => "campaign-search",
                _ => "filter",
            };
            self.search_focus = self.search_id(key);
            return self.search_focus.is_some();
        }
        // Preferences lives inside the signed-in avatar menu.
        if action == "a:preferences" && self.bindings.values().any(|b| b.action == "a:menu") {
            self.app.accounts_action(action, "");
            return true;
        }
        if let Some((&id, _)) = self
            .bindings
            .iter()
            .find(|(_, b)| b.kind == "button" && b.action == action)
        {
            return self.input(id, "click", "");
        }
        false
    }
    /// Interpret a GPUI control event. Stale handles are inert.
    pub fn input(&mut self, id: u32, event: &str, value: &str) -> bool {
        if event != "focus" {
            self.turns.chord = None;
        }
        if id == 0 && event == "theme" {
            if self.app.logged_in {
                if self.app.tab != "Preferences" && self.app.modal.is_empty() {
                    self.app
                        .request("a:cycle", "GET", "/account/settings", Value::Null);
                }
            } else {
                self.app.profile = accounts::preferences::cycle(&self.app.profile);
            }
            return true;
        }
        let Some(b) = self.bindings.get(&id) else {
            return false;
        };
        if self.app.accounts.saving.is_some() {
            return false;
        }
        let key = &b.key;
        if key == "session-filter" && self.app.tab == "Transcript" {
            return self.app.find_input(event, value);
        }
        let mut action = b.action.as_str();
        let mut arg = value;
        match event {
            "focus" => return false,
            "click" if b.kind == "file" => {
                self.app.effect(json!({"kind":"file","id":id,"key":key}));
                return false;
            }
            "click" if matches!(b.kind.as_str(), "checkbox" | "radio") => {
                arg = if b.checked && b.kind == "checkbox" {
                    "false"
                } else {
                    "true"
                };
                self.app.set(key, arg);
            }
            "input" | "change" => {
                if self.app.get(key) == value && event == "input" && b.kind != "range" {
                    return false;
                }
                self.app.set(key, value);
                if event == "input" && !matches!(b.kind.as_str(), "search" | "range") {
                    // Validate as the page changes, but issue a read only on Go or Enter.
                    return key == "relay-page" || self.app.tab == "Preferences";
                }
            }
            "enter" | "shift-enter" => {
                if action.is_empty() {
                    action = &self.primary;
                }
            }
            "selection" | "bold" | "italic" | "preview" if key == "c:text" => {
                self.app.action(&format!("c:{event}"), value);
                return event != "selection";
            }
            "selection" | "bold" | "italic" | "preview" if key == "n:text" => {
                self.app.action(&format!("n:{event}:{key}"), value);
                return event != "selection";
            }
            "click" => {}
            _ => return false,
        }
        if event == "click" {
            match action {
                "k:clear-filters" => self.search_focus = self.search_id("k:query"),
                "n:clear-filters" => self.search_focus = self.search_id("n:filter"),
                _ => {}
            }
        }
        if !action.is_empty() {
            self.app.action(action, arg);
        }
        true
    }
    /// Current volume for an authorised transport slider. The browser may
    /// update its readout without replacing a control during a pointer drag.
    pub fn playback_slider(&self, id: u32) -> Option<u8> {
        let b = self.bindings.get(&id)?;
        (b.kind == "range" && matches!(b.action.as_str(), "s:volume" | "s:seek"))
            .then(|| self.app.playback_volume())
    }

    /// Consume a media progress event. A position and clock label permit a
    /// partial repaint. All other state changes require the full control tree.
    pub fn playback_motion(&mut self, value: &str) -> Option<(f64, String)> {
        self.app.playback_motion(value)
    }

    /// Complete an effect or deliver an event from the platform.
    pub fn event(&mut self, action: &str, value: &str) {
        match action {
            "refresh-tick" => self.refresh_tick(),
            "catalogue-expired" => {
                self.app.expire_live_catalogue(value);
            }
            "watch" => {
                self.refresh.wake = true;
                self.app.action(action, value);
            }
            "offline-result" => self.app.offline_result(value),
            "compact" => self.app.compact = value == "true",
            "history" => self.app.restore_route(value),
            "response" => {
                if let Ok(mut r) = serde_json::from_str::<Value>(value)
                    && let Some(id) = r["id"].as_u64().and_then(|i| u32::try_from(i).ok())
                    && let Some(request) = self.pending.remove(&id)
                {
                    let tag = s(&request, "tag");
                    let status = r["status"].as_u64().unwrap_or(0) as u16;
                    self.app.connection.online = Some(status != 0);
                    if status == 401 && r["expired"] == true {
                        self.app.end_session(tag == "a:end");
                        self.app.notice = "Your server session ended. Sign in again.".into();
                        self.pending.clear();
                    } else if request["workspace"] == self.app.workspace["id"]
                        && if tag.starts_with("a:") {
                            self.app.accounts_current(
                                tag,
                                request["generation"].as_u64().unwrap_or_default(),
                                request["form_epoch"].as_u64().unwrap_or_default(),
                            )
                        } else {
                            request["generation"] == self.app.generation
                                && (matches!(tag, "items" | "transcript")
                                    || tag.starts_with("c:load:")
                                    || tag.starts_with("k:statistics:")
                                    || request["form_epoch"] == self.app.form_epoch)
                        }
                    {
                        self.refresh_result(tag, status);
                        if (200..300).contains(&status) {
                            self.app.reply(tag, r["data"].take());
                        } else if tag.starts_with("s:listen:") {
                            self.app.listen_failed(tag);
                            self.app.notice = s(&r, "error").into();
                        } else if tag.starts_with("k:statistics:") {
                            self.app.statistics_reply(tag, Value::Null);
                            self.app.notice = s(&r, "error").into();
                        } else if tag == "items" {
                            self.app.knowledge.status = knowledge::LibraryStatus::Unavailable;
                            if matches!(status, 403 | 404) {
                                self.app.reply(tag, Value::Null);
                            }
                            self.app.notice = s(&r, "error").into();
                        } else if matches!(tag, "s:jobs" | "s:offers")
                            && matches!(status, 403 | 404)
                        {
                            self.app.go("Home");
                            self.app.accounts_refresh();
                            self.app.notice = "Job access changed. Reopen the session.".into();
                        } else if tag == "s:offers" {
                            self.app.reply(tag, Value::Null);
                        } else if tag.starts_with("n:public:") {
                            self.app.notebook_reply(tag, Value::Bool(false));
                        } else if tag == "s:draft-saved" && matches!(status, 403 | 404 | 409) {
                            self.app.go("Transcript");
                            self.app.accounts_refresh();
                            self.app.notice="Session or access changed. Check the latest version before reviewing again.".into();
                        } else if tag.starts_with("a:") {
                            self.app.accounts_error(tag, status, s(&r, "error"));
                        } else if tag.starts_with("c:") {
                            self.app.collections_error(tag, s(&r, "error"));
                        } else {
                            self.app.notice = s(&r, "error").into();
                        }
                    }
                }
            }
            "stored" => {
                if let Some((data, tag, reply)) = self.app.tour.pending.take() {
                    if value == "ok" {
                        self.app.tour.data = data;
                        self.app.items = arr(&self.app.tour.data, "items").to_vec();
                        self.app.reply(&tag, reply);
                    } else {
                        self.app.accounts.saving = None;
                        self.app.notice =
                            "Unable to save the demo. Check tab storage or reset the demo.".into();
                    }
                }
            }
            "logout" => {
                self.pending.clear();
                self.app.logout();
            }
            _ => self.app.action(action, value),
        }
    }
    /// Resolve tour requests locally. Return only browser I/O and server effects.
    pub fn effects(&mut self) -> Vec<Value> {
        self.app.prepare_journal_discussion();
        let mut out = Vec::new();
        // Only retain lookup hints for this tab. A fresh catalogue, never the
        // browser, determines the selected session and all access rights.
        if !self.app.demo && self.app.logged_in && !self.app.catalog.is_null() {
            let workspace = s(&self.app.workspace, "id");
            let session = s(&self.app.selected, "id");
            if self.remembered.0 != workspace || self.remembered.1 != session {
                out.push(json!({"kind":"selection", "workspace":workspace, "session":session}));
                self.remembered = (workspace.into(), session.into());
            }
        }
        while !self.app.effects.is_empty() {
            for mut e in std::mem::take(&mut self.app.effects) {
                // Keep the account and catalogue watches alive to detect revocation.
                // No campaign payload or media may cross a paused boundary.
                if self.app.paused_path(s(&e, "path"))
                    || (self.app.campaign_paused()
                        && matches!(
                            s(&e, "kind"),
                            "editor"
                                | "a:relay-copy"
                                | "a:relay-start"
                                | "a:relay-library"
                                | "a:relay-refresh"
                                | "a:wizard-open"
                                | "a:wizard-send"
                                | "a:wizard-world-start"
                                | "a:relay-request"
                        ))
                {
                    self.app.notice = "Resume sync to access the server for this campaign.".into();
                    continue;
                }
                if e["kind"] != "request" {
                    if e["kind"] == "logout" {
                        self.pending.clear();
                    }
                    out.push(e);
                    continue;
                }
                if !self.app.demo {
                    // The catalogue socket may schedule another read before a
                    // previous one completes. Only the newest view may win.
                    if matches!(
                        s(&e, "tag"),
                        "items" | "transcript" | "s:jobs" | "s:offers" | "s:reviews" | "s:receipt"
                    ) {
                        self.pending.retain(|_, prior| prior["tag"] != e["tag"]);
                    }
                    self.sequence += 1;
                    e["id"] = json!(self.sequence);
                    self.pending.insert(self.sequence,json!({"tag":e["tag"],"workspace":e["workspace"],"generation":e["generation"],"form_epoch":e["form_epoch"],"method":e["method"],"path":e["path"]}));
                    out.push(e);
                    continue;
                }
                let mut data = self.app.tour.data.clone();
                let method = s(&e, "method");
                let tag = s(&e, "tag");
                match tour::route(&mut data, method, s(&e, "path"), &e["body"], &self.app.now) {
                    Err(message) => {
                        self.app.accounts.saving = None;
                        self.app.notice = message;
                    }
                    Ok(result) if method == "GET" => self.app.reply(tag, result),
                    Ok(_) if self.app.tour.pending.is_some() => {
                        self.app.notice = "Wait for the current save to finish.".into()
                    }
                    Ok(result) => {
                        out.push(json!({"kind":"save","slot":self.app.tour.slot,"data":data,"confirm":true}));
                        self.app.tour.pending = Some((data, tag.into(), result));
                    }
                }
            }
        }
        self.schedule_refresh(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(node: &'a Node, action: &str) -> Option<&'a Node> {
        if node.action == action {
            return Some(node);
        }
        node.children.iter().find_map(|child| find(child, action))
    }

    fn campaign_controller() -> Controller {
        let mut c = Controller::default();
        c.app.logged_in = true;
        c.app.workspace = json!({"id":"north","user_id":"sam","role":"owner"});
        c.app.selected = json!({"id":"c1/s1","campaign_id":"c1"});
        c.app.transcript = json!({"version":1,"live":false,"id":"s1","lines":[]});
        c.app.tab = "Transcript".into();
        c
    }

    #[test]
    fn palette_search_is_local_authorised_and_restores_the_underlying_filter() {
        let mut c = campaign_controller();
        c.app.selected["access"] = json!({"transcript":false,"audio":false});
        c.app.go("Graph");
        c.app.set("k:query", "coast");
        c.view();
        assert!(c.shortcut("Mod+K"));
        let field = c.view().focus;
        assert_eq!(c.bindings[&field].key, "x:query");
        assert!(!c.bindings.values().any(|b| matches!(
            b.action.as_str(),
            "tab:Transcript" | "tab:Jobs" | "tab:Foundry" | "tab:Audio"
        )));
        assert!(c.input(field, "input", "unknown"));
        c.view();
        assert!(c.primary.is_empty());
        c.event("escape", "");
        assert_eq!(c.app.get("k:query"), "coast");
        assert!(c.app.get("x:query").is_empty());
        c.view();
        assert!(c.shortcut("Mod+K"));
        let field = c.view().focus;
        assert!(c.input(field, "input", "TIMELINE"));
        c.view();
        assert!(c.input(field, "enter", ""));
        assert_eq!(c.app.tab, "Timeline");
    }

    #[test]
    fn account_pages_retain_campaign_navigation_and_protect_edited_preferences() {
        for compact in [true, false] {
            let mut c = campaign_controller();
            c.app.compact = compact;
            for page in ["Settings", "WorkspaceAdmin", "CampaignAdmin"] {
                c.app.go(page);
                c.view();
                for action in ["drawer", "tab:Transcript", "tab:Notebook", "tab:Knowledge"] {
                    assert!(
                        c.bindings.values().any(|b| b.action == action),
                        "{page}: {action}"
                    );
                }
            }
            c.app.go("Graph");
            c.app
                .accounts_reply("a:preferences", json!({"default_visibility":"private"}));
            c.view();
            assert!(c.bindings.values().any(|b| b.action == "tab:Transcript"));
            c.app.set("backward", 81);
            c.view();
            assert!(
                !c.bindings
                    .values()
                    .any(|b| b.action == "tab:Transcript" || b.action == "drawer")
            );
            c.app.restore_route("transcript");
            assert_eq!(c.app.tab, "Preferences");
            assert_eq!(c.app.get("backward"), "81");
            c.app.accounts_action("a:cancel-preferences", "");
            assert_eq!(c.app.tab, "Graph");
        }
    }

    #[test]
    fn watching_intelligence_reads_only_the_current_review() {
        let mut c = campaign_controller();
        c.app.selected["revision"] = json!(1);
        c.app.sessions_action("s:reviews", "");
        let first = c
            .effects()
            .into_iter()
            .find(|e| e["tag"] == "s:reviews")
            .expect("history");
        c.event("response", &json!({"id":first["id"],"status":200,"data":{"version":1,"runs":[{"status":"running"}]}}).to_string());
        assert!(
            c.effects()
                .iter()
                .any(|e| e["kind"] == "refresh-timer" && e["ms"] == 5000)
        );
        c.event("refresh-tick", "");
        let effects = c.effects();
        assert!(
            effects
                .iter()
                .any(|e| e["tag"] == "s:reviews" && e["method"] == "GET")
        );
        assert!(!effects.iter().any(|e| e["method"] == "POST"));
        c.app.close();
        c.event("refresh-tick", "");
        assert!(!c.effects().iter().any(|e| e["tag"] == "s:reviews"));
    }

    #[test]
    fn worker_preflight_stops_when_submitted_and_ignores_late_answers() {
        let mut c = campaign_controller();
        c.app.selected["revision"] = json!(1);
        c.app.sessions_action("s:job", "");
        assert!(
            c.effects()
                .iter()
                .any(|e| e["kind"] == "refresh-timer" && e["ms"] == 100)
        );
        c.event("refresh-tick", "");
        let read = c
            .effects()
            .into_iter()
            .find(|e| e["tag"] == "s:offers")
            .expect("preflight");
        assert_eq!(read["method"], "GET");
        c.app.set("prompt", "Draft");
        c.app.sessions_action("s:submit", "");
        assert_eq!(
            c.effects().iter().filter(|e| e["method"] == "POST").count(),
            1
        );
        c.event(
            "response",
            &json!({"id":read["id"],"status":200,"data":{"offers":[]}}).to_string(),
        );
        assert_eq!(c.app.get("prompt"), "Draft");
        c.event("refresh-tick", "");
        assert!(
            c.effects()
                .iter()
                .all(|e| e["tag"] != "s:offers" && e["method"] != "POST")
        );
    }

    #[test]
    fn job_refresh_coalesces_hints_honours_deadlines_and_stops_on_revocation() {
        let mut c = campaign_controller();
        c.app.selected["revision"] = json!(1);
        c.app.go("Jobs");
        let jobs = |effects: Vec<Value>| {
            effects
                .into_iter()
                .find(|e| e["tag"] == "s:jobs")
                .expect("job summary")
        };
        let timer = |effects: Vec<Value>| {
            effects
                .into_iter()
                .find(|e| e["kind"] == "refresh-timer")
                .expect("timer")["ms"]
                .clone()
        };
        let first = jobs(c.effects());
        c.event("watch", "");
        c.event("watch", "");
        assert!(
            c.effects()
                .iter()
                .all(|e| e["tag"] != "s:jobs" && e["kind"] != "refresh-timer")
        );
        c.event(
            "response",
            &json!({"id":first["id"], "status":200,"data":[]}).to_string(),
        );
        assert_eq!(timer(c.effects()), 100);
        c.event("refresh-tick", "");
        let next = jobs(c.effects());
        assert_eq!(next["method"], "GET");
        c.event(
            "response",
            &json!({"id":next["id"], "status":200,
            "data":[{"status":"queued","check_after_ms":1}]})
            .to_string(),
        );
        assert_eq!(timer(c.effects()), 1000);
        for delay in [5000, 10000] {
            c.event("refresh-tick", "");
            let pending = jobs(c.effects());
            c.event(
                "response",
                &json!({"id":pending["id"],"status":503}).to_string(),
            );
            assert_eq!(timer(c.effects()), delay);
        }
        c.event("refresh-tick", "");
        let pending = jobs(c.effects());
        c.event(
            "response",
            &json!({"id":pending["id"],"status":403}).to_string(),
        );
        assert_eq!(c.app.tab, "Home");
        c.event("refresh-tick", "");
        assert!(
            c.effects()
                .iter()
                .all(|e| e["tag"] != "s:jobs" && e["kind"] != "refresh-timer")
        );
    }

    #[test]
    fn paused_campaign_keeps_grant_checks_and_blocks_media_and_edits() {
        let mut c = campaign_controller();
        c.event("x:status", "");
        c.event("x:pause", "");
        assert!(c.app.campaign_paused());
        assert!(c.app.transcript.is_object());
        c.app.request(
            "s:saved",
            "POST",
            "/workspaces/north/sessions/c1/s1/edit",
            json!({}),
        );
        c.app.request(
            "items",
            "GET",
            "/workspaces/north/campaigns/c1/materials",
            Value::Null,
        );
        c.app
            .effect(json!({"kind":"s:upload","path":"/workspaces/north/sessions/c1/s1/audio"}));
        c.event("watch", "");
        let effects = c.effects();
        let list = &effects
            .iter()
            .find(|e| e["kind"] == "pause-list")
            .expect("persisted mode")["list"];
        assert_eq!(list, &json!(["sam/north/c1"]));
        let requests = effects
            .iter()
            .filter(|e| e["kind"] == "request")
            .collect::<Vec<_>>();
        assert_eq!(requests.len(), 1);
        assert!(s(requests[0], "tag").starts_with("a:catalog:"));
        assert!(!effects.iter().any(|e| e["kind"] == "s:upload"));
        let response = json!({"id":requests[0]["id"],"status":0});
        c.event("response", &response.to_string());
        assert!(c.app.transcript.is_object());
        c.event("watch", "");
        let id = c
            .effects()
            .into_iter()
            .find(|e| e["kind"] == "request")
            .expect("new catalogue")["id"]
            .clone();
        c.event("response", &json!({"id":id,"status":403}).to_string());
        assert!(c.app.transcript.is_null());
        let mut other = campaign_controller();
        other.app.connection.restore(list);
        assert!(other.app.campaign_paused());
        other.app.workspace["user_id"] = json!("pat");
        assert!(!other.app.campaign_paused());
        other.app.workspace["user_id"] = json!("sam");
        assert!(!other.app.paused_path("/workspaces/north/sessions/c10/s1"));
        assert!(
            other
                .app
                .paused_path("/workspaces/north/members?campaign_id=c1")
        );
        assert!(
            !other
                .app
                .paused_path("/workspaces/north/members?campaign_id=c10")
        );
        assert!(
            !other
                .app
                .paused_path("/workspaces/south/members?campaign_id=c1")
        );
        other.event("x:status", "");
        other.event("x:resume", "");
        assert!(!other.app.campaign_paused());
        assert!(other.effects().iter().any(|e| e["tag"] == "transcript"));
    }

    #[test]
    fn activity_uses_the_real_request_metadata_without_storing_bodies() {
        let mut c = campaign_controller();
        c.app.request(
            "s:saved",
            "POST",
            "/workspaces/north/sessions/c1/s1/edit",
            json!({"sensitive":true}),
        );
        c.effects();
        c.view();
        assert!(c.pending.values().all(|r| r.get("body").is_none()));
        assert_eq!(c.app.connection.sending, 1);
    }

    #[test]
    fn refresh_restores_only_a_currently_permitted_catalogue_selection() {
        for (requested, expected) in [("graph", "graph"), ("transcript", "home"), ("jobs", "home")]
        {
            let mut c = Controller::start(json!({"authenticated":true,"route":requested,
                "selection":{"workspace":"two","session":"c/restricted"}}));
            c.app.accounts_reply(
                "a:spaces",
                json!([{"id":"one"},{"id":"two","role":"viewer"}]),
            );
            assert_eq!(c.app.workspace["id"], "two");
            assert_eq!(c.view().route, "");
            c.app.accounts_reply("a:catalog:1",json!({"sessions":[
                {"id":"c/other","campaign_id":"c"},
                {"id":"c/restricted","campaign_id":"c","access":{"transcript":false,"audio":false}}
            ]}));
            assert_eq!(c.app.selected["id"], "c/restricted");
            assert_eq!(c.view().route, expected);
            assert!(c.effects().iter().all(|e| e["tag"] != "transcript"));
        }
    }

    #[test]
    fn shortcuts_only_use_available_controls_and_focus_one_search() {
        let mut c = Controller::start(json!({"demo":true,"auto":true,"slot":42}));
        c.view();
        assert!(!c.shortcut("4"), "Foundry is unavailable in the demo");
        assert!(!c.shortcut("g"), "Graph requires the Knowledge toolbar");
        for (key, tab, search) in [
            ("2", "Notebook", "n:filter"),
            ("3", "Knowledge", "k:query"),
            ("b", "Board", "k:query"),
            ("g", "Graph", "k:query"),
            ("t", "Timeline", "k:query"),
            ("1", "Transcript", "session-filter"),
        ] {
            assert!(c.shortcut(key), "{tab}");
            assert!(!c.shortcut("f"), "previous bindings are stale");
            c.view();
            assert_eq!(c.app.tab, tab);
            assert!(!c.shortcut(key), "avoid reloading {tab}");
            assert!(c.shortcut("f"), "find in {tab}");
            let focus = c.view().focus;
            assert_eq!(c.bindings[&focus].key, search);
            assert_eq!(c.view().focus, 0);
        }
        assert!(c.shortcut("h"));
        c.view();
        assert!(c.shortcut("q"));
        assert_eq!(c.app.modal, "s:queue");
        c.view();
        assert!(!c.shortcut("2"));
        assert!(!c.shortcut("p"));
    }

    #[test]
    fn clear_filters_returns_focus_to_the_active_search() {
        let mut c = Controller::start(json!({"demo":true,"auto":true,"slot":3}));
        for tab in ["Graph", "Knowledge"] {
            c.app.go(tab);
            c.app.set("k:query", "absent");
            c.view();
            let id = c
                .bindings
                .iter()
                .find(|(_, b)| b.action == "k:clear-filters")
                .map(|(&id, _)| id)
                .expect("clear action");
            assert!(c.input(id, "click", ""));
            let focus = c.view().focus;
            assert_eq!(c.bindings[&focus].key, "k:query");
            assert_eq!(c.view().focus, 0);
        }
    }

    #[test]
    fn foundry_shortcut_follows_transcript_access() {
        let mut c = Controller::default();
        c.app.logged_in = true;
        c.app.tab = "Home".into();
        c.app.selected = json!({"access":{"transcript":false}});
        c.view();
        assert!(!c.shortcut("4"));
        c.app.selected["access"]["transcript"] = json!(true);
        c.view();
        assert!(c.shortcut("4"));
        assert_eq!(c.app.tab, "Foundry");
    }

    #[test]
    fn shortcuts_obey_custom_bindings_and_protect_account_edits() {
        let mut c = Controller::start(json!({"demo":true}));
        c.view();
        assert!(!c.shortcut("p"));
        c.app.enter_demo();
        let mut p = c.preferences();
        p.hotkeys[13] = [String::new(), "X".into()];
        c.app.profile = json!({"preferences":p});
        c.view();
        assert!(!c.shortcut("p"));
        c.app.accounts.menu = true;
        assert!(!c.shortcut("x"));
        c.app.accounts.menu = false;
        assert!(c.shortcut("x"));
        c.effects();
        c.view();
        assert_eq!(c.app.tab, "Preferences");
        assert!(!c.shortcut("2"));
        assert!(!c.shortcut("x"));
    }

    #[test]
    fn graph_navigation_uses_local_data_and_retires_old_handles() {
        let mut c = Controller::start(json!({"demo":true,"auto":true,"slot":42}));
        let library = find(&c.view(), "tab:Knowledge").expect("knowledge tab").id;
        assert!(c.input(library, "click", ""));
        let go = find(&c.view(), "tab:Graph").expect("graph tab").id;
        assert!(c.input(go, "click", ""));
        let root = c.view();
        assert!(!c.input(go, "click", ""));
        assert!(find(&root, "k:focus").expect("entry choices").options.len() >= 10);
        assert_eq!(
            c.bindings
                .values()
                .filter(|b| b.action.starts_with("k:node:"))
                .count(),
            8
        );
        assert!(c.effects().iter().all(|e| e["kind"] != "request"));
    }

    #[test]
    fn password_does_not_round_trip_through_the_view() {
        let mut c = Controller::start(json!({"demo":true}));
        c.view();
        let handle = *c
            .bindings
            .iter()
            .find(|(_, b)| b.kind == "password")
            .expect("password field")
            .0;
        assert!(!c.input(handle, "input", "synthetic-secret"));
        assert!(!format!("{:?}", c.view()).contains("synthetic-secret"));
        assert!(!format!("{c:?}").contains("synthetic-secret"));
        assert!(c.bindings.contains_key(&handle));
    }

    #[test]
    fn translate_fixed_labels_without_changing_names_or_actions() {
        let mut c =
            Controller::start(json!({"demo":true,"auto":true,"languages":["xx","de-DE","en"]}));
        c.app.selected["campaign"] = json!("Notebook");
        let page = c.view();
        let tab = find(&page, "tab:Notebook").expect("notebook tab");
        assert_eq!(tab.text, c.app.labels["Notebook"]);
        assert_ne!(tab.text, "Notebook");
        let mut name = text("h2", "Notebook");
        c.bind(&mut name, &mut HashMap::new(), &mut 0);
        assert_eq!(name.text, "Notebook");
        let mut kind = select("n:kind", "note", vec![("note".into(), "Note".into())]);
        c.bind(&mut kind, &mut HashMap::new(), &mut 0);
        assert_eq!(kind.options[0].label, c.app.labels["Note"]);
        assert_eq!(kind.options[0].value, "note");
        let mut line = select("n:line", "id", vec![("id".into(), "Note".into())]);
        c.bind(&mut line, &mut HashMap::new(), &mut 0);
        assert_eq!(line.options[0].label, "Note");
        c.app.sessions_action("s:highlight:0", "");
        let page = c.view();
        let chip = find(&page, "s:swatch:1").expect("first colour");
        assert_eq!(chip.hint, "Gelb · 1");
        assert!(chip.text.is_empty());
        let reset = find(&page, "s:swatch:0").expect("theme colour");
        assert!(reset.hint.starts_with("Zurücksetzen"));
    }
    #[test]
    fn translated_metadata_keeps_user_titles_and_filters_in_their_original_domain() {
        let mut c = Controller::start(json!({"demo":true,"auto":true,"languages":["de-AT"]}));
        c.app.go("Notebook");
        let page = c.view();
        assert_eq!(
            find(&page, "n:unread").expect("unread").text,
            "Ungelesen · 0"
        );
        c.app.go("Board");
        let page = c.view();
        let group = find(&page, "k:group").expect("group");
        assert_eq!(group.hint, "Gruppieren nach");
        assert!(
            group
                .options
                .iter()
                .any(|c| c.value == "Status" && c.label == "Nach Status gruppieren")
        );
        let lane = find(&page, "k:lane").expect("lane");
        assert!(
            lane.options
                .iter()
                .any(|c| c.value == "Open questions" && c.label.starts_with("Offene Fragen · "))
        );
        assert!(c.input(lane.id, "change", "Open questions"));
        assert_eq!(
            find(&c.view(), "k:lane").expect("focused").value,
            "Open questions"
        );

        c.app.go("Graph");
        c.app.items = vec![
            json!({"id":"a","title":"Sources","kind":"knowledge","category":"Lore","related":["b"]}),
            json!({"id":"b","title":"Incoming","kind":"knowledge","category":"Location"}),
        ];
        c.app.graph_start();
        let page = c.view();
        let card = find(&page, "k:node:b").expect("connected card");
        let view = card.card.as_ref().expect("presentation");
        assert_eq!(view.title, "Incoming");
        assert_eq!(view.category, "Ort");
        assert_eq!(view.excerpt, "→ Ausgehend");
        assert!(card.text.contains("Incoming, Ort, → Ausgehend"));
        assert_eq!(
            find(&page, "k:focus").expect("names").options[0].label,
            "Sources"
        );
        assert!(c.input(card.id, "click", ""));
        let page = c.view();
        assert_eq!(
            find(&page, "k:node:a")
                .expect("reverse")
                .card
                .as_ref()
                .expect("card")
                .excerpt,
            "← Eingehend"
        );
        c.app.end_session(true);
        assert_eq!(c.app.message("Sources"), "Quellen");
    }

    #[test]
    fn expired_tour_is_not_restored() {
        let c =
            Controller::start(json!({"demo":true,"slot":2,"saved":{"slot":1,"data":{"lines":[]}}}));
        assert!(!c.app.logged_in);
        assert!(c.app.tour.data.is_null());
    }

    #[test]
    fn older_refresh_cannot_replace_newer_data_or_another_workspace() {
        let mut c = Controller::default();
        c.app.workspace = json!({"id":"one"});
        let refresh = |c: &mut Controller| {
            c.app.request("items", "GET", "/test", Value::Null);
            c.effects()[0]["id"].clone()
        };
        let first = refresh(&mut c);
        let second = refresh(&mut c);
        let reply = |c: &mut Controller, id: Value, title: &str| {
            c.event(
                "response",
                &json!({"id":id,"status":200,"data":[{"title":title}]}).to_string(),
            );
        };
        reply(&mut c, second, "latest");
        reply(&mut c, first, "obsolete");
        assert_eq!(c.app.items[0]["title"], "latest");
        let third = refresh(&mut c);
        c.app.workspace = json!({"id":"two"});
        c.app.items.clear();
        reply(&mut c, third, "unrelated");
        assert!(c.app.items.is_empty());
    }

    #[test]
    fn embedded_editor_requires_copy_and_transcript_access() {
        let mut c = Controller::default();
        c.app.selected = json!({"id":"c/s","access":{"copy":false}});
        c.event("editor-ready", "");
        c.event("editor", "");
        assert!(c.effects().is_empty());
        c.app.selected["access"]["copy"] = json!(true);
        c.event("editor", "");
        assert_eq!(c.effects()[0]["params"]["session"], "s");
    }
}
