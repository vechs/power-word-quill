//! Campaign editor draft and explicit, recording-scoped Foundry connection.
//! The shared backend owns credentials on disk, TLS and event validation.
use super::*;
use quill_core::foundry::{Dice, DieStyle, Event, FaceState, Keep, request};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
mod preset;
pub(super) use preset::Preset;

#[derive(Clone, Deserialize, Serialize)]
struct Config {
    url: String,
    secret: String,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    excluded: BTreeSet<String>,
}

const CATEGORIES: &[(&str, &str)] = &[
    ("chat", "Chat"),
    ("roll", "Other rolls"),
    ("hero_point", "Hero Points"),
    ("attack", "Attacks"),
    ("damage", "Damage"),
    ("healing", "Healing"),
    ("spell", "Spells"),
    ("check", "Checks"),
    ("save", "Saves"),
    ("action", "Actions"),
    ("initiative", "Initiative"),
    ("encounter", "Encounters"),
];

#[derive(Default)]
pub(super) struct Registration {
    current: Option<Config>,
    changed: bool,
}

impl Registration {
    pub(super) fn load(folder: &Path) -> StorageResult<Self> {
        let data = request(&json!({"action":"load", "folder":folder}))?;
        Ok(Self {
            current: serde_json::from_value(data)?,
            changed: false,
        })
    }

    pub(super) fn registered(&self) -> bool {
        self.current.is_some()
    }

    fn validate(&self, config: &Config) -> StorageResult<()> {
        if self.current.as_ref().is_some_and(|previous| {
            previous.secret == config.secret
                && previous.url.trim_end_matches('/') != config.url.trim_end_matches('/')
        }) {
            return Err(io::Error::other(tr(
                "Generate a new token before changing the relay URL.",
            ))
            .into());
        }
        request(&json!({"action":"validate","config":config}))?;
        Ok(())
    }

    pub(super) fn save(&self, folder: &Path) -> StorageResult<()> {
        if self.changed {
            request(&json!({"action":"save","folder":folder,"config":self.current}))?;
        }
        Ok(())
    }

    pub(super) fn configure(&self, linked: bool, cx: &Context<Desktop>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_2()
            .my_1()
            .child(
                action_button(
                    "foundry-settings",
                    "link.svg",
                    if linked {
                        tr("Virtual tabletop")
                    } else if self.registered() {
                        tr("Edit FoundryVTT")
                    } else {
                        tr("Register FoundryVTT")
                    },
                )
                .on_click(cx.listener(|v, _, window, cx| v.foundry_dialog(window, cx))),
            )
            .when(self.registered(), |row| {
                row.child(label(tr("Registered")).text_color(color(ACCENT)).flex_1())
                    .child(
                        button("foundry-remove", tr("Remove"))
                            .text_color(color(DANGER))
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(Dialog::Campaign { foundry, .. }) = &mut view.dialog {
                                    foundry.current = None;
                                    foundry.changed = true;
                                    view.error = Some(
                                        tr("Remove the desktop token in Foundry to revoke access.")
                                            .into(),
                                    );
                                }
                                cx.notify();
                            })),
                    )
            })
    }
}

pub(super) fn event_label(code: &str) -> &'static str {
    match code {
        "hero_point" => tr("Hero Point reroll"),
        "chat" => tr("Chat"),
        "roll" => tr("Dice roll"),
        "attack" => tr("Attack"),
        "damage" => tr("Damage"),
        "spell" => tr("Spell"),
        "check" => tr("Check"),
        "save" => tr("Save (roll)"),
        "initiative" => tr("Initiative"),
        "healing" => tr("Healing"),
        "encounter_start" | "encounter_end" => tr("Encounter"),
        "round" => tr("Round"),
        "turn" => tr("Turn"),
        _ => tr("Action"),
    }
}

fn generate() -> StorageResult<String> {
    Ok(serde_json::from_value(request(
        &json!({"action":"generate"}),
    )?)?)
}

impl Desktop {
    pub(super) fn foundry_heading(&self) -> &'static str {
        if matches!(
            &self.dialog,
            Some(Dialog::Foundry {
                preset: Some(_),
                ..
            })
        ) {
            return tr("Virtual tabletop");
        }
        if let Some(Dialog::Foundry { parent, .. }) = &self.dialog
            && matches!(&**parent, Dialog::Campaign { foundry, .. } if foundry.registered())
        {
            tr("Edit FoundryVTT")
        } else {
            tr("Register FoundryVTT")
        }
    }

    fn foundry_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Campaign {
            foundry, existing, ..
        }) = &self.dialog
        else {
            return;
        };
        let linked = self.linked_tabletop(*existing);
        let current = foundry.current.clone();
        let config = match current {
            Some(config) => config,
            None => {
                // A server campaign may be read-only. Wait for its provider
                // before allocating any local Foundry registration.
                let secret = if linked {
                    String::new()
                } else {
                    let Some(key) = self.result(generate(), cx) else {
                        return;
                    };
                    key
                };
                Config {
                    url: String::new(),
                    secret,
                    excluded: BTreeSet::new(),
                }
            }
        };
        let url = field(config.url, cx);
        if !linked {
            window.focus(&url.read(cx).focus_handle(cx), cx);
        }
        let Some(parent) = self.dialog.take().map(Box::new) else {
            return;
        };
        self.dialog = Some(Dialog::Foundry {
            preset: None,
            parent,
            url,
            secret: config.secret,
            excluded: config.excluded,
            copied: false,
        });
        self.error = None;
        self.load_relay(preset::Action::Refresh, cx);
        cx.notify();
    }

    pub(super) fn foundry_form(
        &self,
        url: &Field,
        copied: bool,
        excluded: &BTreeSet<String>,
        cx: &Context<Self>,
    ) -> Div {
        if !self.registration_visible() {
            return self.provider_panel(cx);
        }
        let copy = button(
            "copy-foundry",
            if copied {
                tr("Token copied")
            } else {
                tr("Copy desktop token")
            },
        )
        .on_click(cx.listener(|v, _, _, cx| {
            if v.registration_visible()
                && let Some(Dialog::Foundry { secret, copied, .. }) = &mut v.dialog
            {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(secret.clone()));
                *copied = true;
            }
            cx.notify();
        }));
        let rotate = button("rotate-foundry", tr("Generate new token")).on_click(cx.listener(
            |v, _, _, cx| {
                if v.registration_visible()
                    && let Some(next) = v.result(generate(), cx)
                    && let Some(Dialog::Foundry {
                        secret,
                        copied,
                        preset,
                        ..
                    }) = &mut v.dialog
                {
                    *secret = next;
                    *copied = false;
                    if let Some(preset) = preset {
                        preset.copied = false;
                    }
                }
                cx.notify();
            },
        ));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(matches!(self.dialog,Some(Dialog::Foundry{preset:Some(_),..})),|form|form.child(self.provider_panel(cx)))
            .child(label(tr("FoundryVTT relay URL")))
            .child(input("foundry-url",url,"https://relay.example.org"))
            .children(self.relay_choice(cx))
            .child(label(tr("Use a trusted relay. In Foundry, paste this private token as your player token and enable Allow desktop library. Active GMs enter the token as GM desktop key and enable the library. Never paste the GM registration secret.")).whitespace_normal())
            .child(div().flex().items_center().gap_2().child(copy).child(rotate))
            .child(label(tr("To revoke a token, replace or remove it in Foundry too.")).whitespace_normal())
            .child(label(tr("Events to record")))
            .child(div().flex().flex_wrap().gap_2().children(CATEGORIES.iter().map(|&(key, name)| {
                let enabled = !excluded.contains(key);
                let name=tr(name);
                let caption = format!("{}  {name}", if enabled { "☑" } else { "☐" });
                button(SharedString::from(format!("foundry-filter-{key}")), caption)
                    .w(px(168.))
                    .when(enabled, |button| button.text_color(color(ACCENT)).bg(color(SELECTED)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(Dialog::Foundry { excluded, .. }) = &mut view.dialog
                            && !excluded.remove(key) { excluded.insert(key.to_owned()); }
                        cx.notify();
                    }))
            })))
            .child(label(tr("Only events shared by your Foundry module can be recorded. Encounters include start, end, rounds and visible player turns.")).whitespace_normal())
            .child(label(tr("Save the campaign, then connect in Foundry VTT to browse. Connect Foundry during recording collects player events separately.")).whitespace_normal())
    }

    // Cancel or Escape returns to the unsaved campaign instead of losing the roster.
    pub(super) fn finish_foundry_dialog(&mut self, apply: bool, cx: &mut Context<Self>) -> bool {
        if apply
            && matches!(self.dialog, Some(Dialog::Foundry { .. }))
            && !self.registration_visible()
        {
            return true;
        }
        let Some(Dialog::Foundry {
            url,
            secret,
            excluded,
            parent,
            ..
        }) = &self.dialog
        else {
            return false;
        };
        let updated = if apply {
            let config = Config {
                url: url.read(cx).as_str().trim().to_owned(),
                secret: secret.clone(),
                excluded: excluded.clone(),
            };
            let Dialog::Campaign { foundry, .. } = &**parent else {
                return false;
            };
            let valid = foundry.validate(&config);
            if self.result(valid, cx).is_none() {
                return true;
            }
            Some(config)
        } else {
            None
        };
        if let Some(Dialog::Foundry { mut parent, .. }) = self.dialog.take() {
            if let (Dialog::Campaign { foundry, .. }, Some(config)) = (&mut *parent, updated) {
                foundry.current = Some(config);
                foundry.changed = true;
            }
            self.dialog = Some(*parent);
        }
        self.error = None;
        cx.notify();
        true
    }
}

#[derive(PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    #[default]
    Disconnected,
    Connecting,
    Reconnecting,
    Connected,
    Error,
}

#[derive(Deserialize)]
struct Drain {
    state: State,
    error: Option<String>,
    events: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Link {
    clock: Option<(f64, Instant)>,
    state: State,
    reason: Option<String>,
    dismissed: bool,
    breaks: Vec<(f64, Option<f64>)>,
    seen: BTreeSet<String>,
}

impl Link {
    pub(super) fn started(&mut self, start: f64, anchor: Instant, paused: bool) {
        self.clock = Some((start, anchor));
        if paused {
            self.pause(true, anchor);
        }
    }
    pub(super) fn pause(&mut self, paused: bool, at: Instant) {
        let Some((start, anchor)) = self.clock else {
            return;
        };
        // Repeated state notifications must be idempotent like Timer::pause.
        // A duplicate open break otherwise suppresses every subsequent roll.
        if paused == self.breaks.last().is_some_and(|(_, end)| end.is_none()) {
            return;
        }
        let time = start + at.saturating_duration_since(anchor).as_secs_f64();
        if paused {
            self.breaks.push((time, None));
        } else if let Some(last) = self.breaks.last_mut() {
            last.1 = Some(time);
        }
    }
    fn active(&self) -> bool {
        matches!(
            self.state,
            State::Connecting | State::Connected | State::Reconnecting
        )
    }

    pub(super) fn diagnostic(&self, cx: &Context<Desktop>) -> Option<Div> {
        let message = self.reason.as_ref().filter(|_| !self.dismissed)?;
        Some(
            Banner::render(
                "dismiss-foundry",
                message,
                self.state != State::Reconnecting,
                cx,
                |v| {
                    if let Some(live) = &mut v.live {
                        live.foundry.dismissed = true;
                    }
                },
            )
            .mx_3()
            .my_1(),
        )
    }
    // Arrival time, not the UI tick, determines whether an event falls inside a break.
    fn line(&mut self, session: Uuid, mut raw: Value) -> Option<Line> {
        let (start, _) = self.clock?;
        let time = raw.as_object_mut()?.remove("received")?.as_f64()?;
        let event: Event = serde_json::from_value(raw).ok()?;
        if time < start || !self.seen.insert(event.id.clone()) {
            return None;
        }
        let mut offset = time - start;
        for &(from, to) in &self.breaks {
            if time < from {
                break;
            }
            let end = to?;
            if time < end {
                return None;
            }
            offset -= end - from;
        }
        Some(Line {
            id: Uuid::new_v4(),
            session,
            session_start: start,
            time,
            source: "Foundry".into(),
            speaker: event.user.clone(),
            actor: event.token.clone(),
            text: event.text.clone(),
            foundry: Some(event),
            recording_offset: Some(offset.max(0.)),
            duration_ms: None,
            speaker_durations_ms: None,
            original_text: None,
            audio_session_id: None,
            origin_line_id: None,
            words: Vec::new(),
            tag: quill_core::classification::unclassified(),
            indexed_confidence: None,
            absorbed_ids: Vec::new(),
        })
    }
}

impl ActiveRecording {
    fn relay(&self, action: &str) -> StorageResult<Value> {
        request(&json!({"action":action,"folder":self.library.folder,"session":self.id}))
    }
    pub(super) fn disconnect_foundry(&mut self) {
        if self.foundry.active() {
            let _ = self.relay("disconnect");
            self.foundry.state = State::Disconnected;
            self.foundry.reason = None;
        }
    }
}

impl Desktop {
    pub(super) fn foundry_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let live = self.live.as_ref()?;
        if live.stopping || live.foundry.clock.is_none() {
            return None;
        }
        let disconnect = live.foundry.active();
        let label = match live.foundry.state {
            State::Connecting => tr("Connecting Foundry · Cancel"),
            State::Reconnecting => tr("Cancel Foundry retry"),
            State::Connected if live.control.paused => tr("Foundry paused · Disconnect"),
            State::Connected => tr("Disconnect Foundry"),
            State::Error => tr("Retry Foundry"),
            State::Disconnected => tr("Connect Foundry"),
        };
        Some(
            button("connect-foundry", label)
                .when(live.foundry.state == State::Connected, |button| {
                    button.text_color(color(FOUNDRY))
                })
                .on_click(cx.listener(move |v, _, _, cx| {
                    if disconnect {
                        v.drain_foundry(cx);
                    }
                    let Some(live) = &mut v.live else { return };
                    live.foundry.dismissed = false;
                    if disconnect {
                        live.disconnect_foundry();
                    } else {
                        match live.relay("connect") {
                            Ok(_) => {
                                live.foundry.state = State::Connecting;
                                live.foundry.reason = None;
                            }
                            Err(error) => {
                                live.foundry.state = State::Error;
                                live.foundry.reason =
                                    Some(crate::i18n::tr_format!("Foundry · {error}", [error]));
                            }
                        }
                    }
                    cx.notify();
                })),
        )
    }

    pub(super) fn drain_foundry(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut().filter(|live| live.foundry.active()) else {
            return;
        };
        let id = live.id;
        let result = live
            .relay("drain")
            .and_then(|raw| Ok(serde_json::from_value::<Drain>(raw)?));
        let batch = match result {
            Ok(batch) => batch,
            Err(error) => {
                live.disconnect_foundry();
                live.foundry.dismissed = false;
                live.foundry.state = State::Error;
                live.foundry.reason = Some(crate::i18n::tr_format!("Foundry · {error}", [error]));
                cx.notify();
                return;
            }
        };
        if live.foundry.state != batch.state || live.foundry.reason != batch.error {
            if batch.state == State::Error {
                live.disconnect_foundry();
            }
            live.foundry.state = batch.state;
            live.foundry.dismissed = false;
            live.foundry.reason = batch.error;
            cx.notify();
        }
        let lines: Vec<_> = batch
            .events
            .into_iter()
            .filter_map(|event| live.foundry.line(id, event))
            .collect();
        for line in lines {
            if let Some(event) = &line.foundry
                && let Some((face, _, _)) = event.roll()
            {
                self.magic.foundry_roll(face, event.die_style);
                cx.notify();
            }
            self.handle_recording(
                id,
                media::Event::Text {
                    line: Box::new(line),
                    dominant: None,
                    voiced_at: None,
                },
                cx,
            );
        }
    }

    pub(super) fn foundry_card(&self, line: &Line, event: &Event, cx: &Context<Self>) -> Div {
        let id = line.id;
        let kind = event_label(&event.kind);
        let marker = matches!(
            event.kind.as_str(),
            "encounter_start" | "encounter_end" | "round" | "turn"
        );
        let who = event.token.as_ref().map_or_else(
            || event.user.clone(),
            |token| format!("{} · {}", event.user, token),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .when(marker, |row| {
                row.border_l_2().border_color(color(ENCOUNTER))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_sm()
                            .text_color(color(if marker { ENCOUNTER } else { FOUNDRY }))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(if marker {
                                glyph(quill_design::Glyph::Flag.path(), 16., ENCOUNTER)
                            } else {
                                glyph(quill_design::Glyph::D20.path(), 16., FOUNDRY)
                            })
                            .child(crate::i18n::tr_format!("FoundryVTT · {kind}", [kind])),
                    )
                    .child(label(store::clock(line.time)))
                    .when(!marker || event.kind == "turn", |row| {
                        row.child(label(who).whitespace_normal())
                    })
                    .when(!self.selection.active(), |row| {
                        // Keep Inspect, Play and Bin together when a long speaker
                        // name pushes the actions onto their own line.
                        row.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_1()
                                .ml_auto()
                                .child(
                                    tool_button(
                                        SharedString::from(format!("open-foundry-{id}")),
                                        "history.svg",
                                        tr("Inspect Foundry event"),
                                    )
                                    .on_click(
                                        cx.listener(move |v, _, _, cx| v.show_world_event(id, cx)),
                                    ),
                                )
                                .child(
                                    tool_button(
                                        SharedString::from(format!("play-foundry-{id}")),
                                        "play.svg",
                                        tr("Play recording at this event"),
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, window, cx| {
                                            window.focus(&v.focus, cx);
                                            v.play_line(id, cx);
                                        },
                                    )),
                                )
                                .child(
                                    tool_button(
                                        SharedString::from(format!("bin-foundry-{id}")),
                                        "bin.svg",
                                        tr("Bin Foundry event"),
                                    )
                                    .on_click(cx.listener(move |v, _, _, cx| v.bin_entry(id, cx))),
                                ),
                        )
                    }),
            )
            .child(event_body(
                &line.text,
                event.roll(),
                event.die_style,
                event.breakdown(),
            ))
    }
}

fn natural_face(face: u8, style: Option<DieStyle>) -> Div {
    let tone = color(FOUNDRY);
    let colours = magic::die::Colours::new(style, tone, color(BACKGROUND));
    div()
        .relative()
        .flex_none()
        .size(px(58.))
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    magic::die::paint(window, bounds.center(), 28., 0., colours);
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(if face < 10 { 15. } else { 12. }))
                .line_height(ui_px(16.))
                .text_color(colours.label)
                .font_weight(gpui::FontWeight::BOLD)
                .child(face.to_string()),
        )
}

/// The live and archived readers share the same result. Only incoming events animate.
pub(super) fn event_body(
    text: &str,
    roll: Option<(u8, i64, i32)>,
    style: Option<DieStyle>,
    detail: Option<(&Dice, i64, i32)>,
) -> Div {
    let tone = color(FOUNDRY);
    let mut row = div()
        .flex()
        .items_center()
        .gap_3()
        .flex_wrap()
        .text_size(ui_px(19.))
        .font_weight(gpui::FontWeight::SEMIBOLD);
    let (modifier, total) = if let Some((face, modifier, total)) = roll {
        row = row.child(natural_face(face, style));
        (modifier, total)
    } else if let Some((dice, modifier, total)) = detail {
        for (i, f) in dice
            .faces
            .iter()
            .filter(|f| f.state == FaceState::Kept)
            .enumerate()
        {
            if i > 0 {
                row = row.child(div().text_color(color(MUTED)).child("+"));
            }
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .py_1()
                    .px_2()
                    .rounded_md()
                    .bg(tone.opacity(0.1))
                    .child(label(format!("d{}", f.sides)))
                    .child(f.value.to_string()),
            );
        }
        (modifier, total)
    } else {
        return div().whitespace_normal().child(text.to_owned());
    };
    if modifier != 0 || roll.is_some() {
        row = row
            .child(
                div()
                    .text_color(color(MUTED))
                    .child(if modifier < 0 { "−" } else { "+" }),
            )
            .child(modifier.unsigned_abs().to_string());
    }
    let mut body = div().flex().flex_col().gap_1().child(
        row.child(div().text_color(color(MUTED)).child("="))
            .child(
                div()
                    .rounded_lg()
                    .px_3()
                    .py_1()
                    .border_1()
                    .border_color(tone.opacity(0.4))
                    .bg(tone.opacity(0.1))
                    .text_color(tone)
                    .text_size(ui_px(24.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(total.to_string()),
            )
            .when_some(text.rsplit_once(" · "), |row, (title, _)| {
                row.child(label(if roll.is_some() {
                    format!("d20  ·  {title}")
                } else {
                    title.to_owned()
                }))
            }),
    );
    if let Some((dice, _, _)) = detail {
        let mut notes = Vec::new();
        if let Some(keep) = dice.keep {
            notes.push(
                match keep {
                    Keep::Highest => tr("Keep highest"),
                    Keep::Lowest => tr("Keep lowest"),
                }
                .to_owned(),
            );
        }
        for f in &dice.faces {
            let action = match f.state {
                FaceState::Kept => continue,
                FaceState::Dropped => tr("Dropped"),
                FaceState::Rerolled => tr("Rerolled"),
            };
            notes.push(format!("{action} d{} ({})", f.sides, f.value));
        }
        if !notes.is_empty() {
            body = body.child(label(notes.join("  ·  ")).whitespace_normal());
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(id: &str, received: f64) -> Value {
        json!({"id":id, "received":received, "kind":"hero_point", "user":"Taylor",
            "token":"Marigold","text":"Reroll with Hero Point · 14 + 5 = 19", "total":19, "d20":14, "dieStyle":{"body":0x334455,"label":0xffffff},
            "dice":{"faces":[{"sides":20,"value":5,"state":"rerolled"},{"sides":20,"value":14,"state":"kept"}]}})
    }

    #[test]
    fn reconnecting_stays_cancellable_and_preserves_timing() {
        let retry: Drain = serde_json::from_value(json!({
            "state": "reconnecting", "error": "Retrying in 2s.", "events": []
        }))
        .expect("valid JSON fixture");
        let mut link = Link {
            state: retry.state,
            reason: retry.error,
            ..Link::default()
        };
        assert!(link.active());
        assert_eq!(link.reason.as_deref(), Some("Retrying in 2s."));
        let start = Instant::now();
        link.started(100., start, false);
        link.pause(true, start + Duration::from_secs(2));
        link.pause(false, start + Duration::from_secs(7));
        let marker = json!({"id":"round1","kind":"round","user":"Encounter","text":"Round 1","received":109.});
        let id = Uuid::new_v4();
        let line = link.line(id, marker.clone()).expect("live Foundry event");
        assert_eq!(line.recording_offset, Some(4.));
        assert_eq!(line.foundry.expect("Foundry metadata").kind, "round");
        link.state = State::Connected;
        assert!(link.line(id, marker).is_none());
    }

    #[test]
    fn registering_a_new_endpoint_needs_a_new_credential() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("Adventure/.callnotes");
        let mut draft = Registration::load(&folder)?;
        assert!(!draft.registered());
        let mut config = Config {
            url: "https://example.org/first".into(),
            secret: generate()?,
            excluded: BTreeSet::from(["chat".into(), "encounter".into()]),
        };
        draft.validate(&config)?;
        draft.current = Some(config.clone());
        draft.changed = true;
        assert!(!Registration::load(&folder)?.registered());
        draft.save(&folder)?;
        let mut saved = Registration::load(&folder)?;
        assert!(saved.registered());
        assert_eq!(
            saved.current.as_ref().expect("registered relay").excluded,
            config.excluded
        );
        config.url = "https://example.org/second".into();
        assert!(saved.validate(&config).is_err());
        config.secret = generate()?;
        saved.validate(&config)?;
        config.url = "http://example.org/unsafe".into();
        assert!(saved.validate(&config).is_err());
        saved.current = None;
        saved.changed = true;
        saved.save(&folder)?;
        assert!(!Registration::load(&folder)?.registered());
        Ok(())
    }

    #[test]
    fn four_hour_rolls_match_the_timer_through_repeated_breaks_and_replays() {
        let session = Uuid::new_v4();
        let anchor = Instant::now();
        let start = 1_751_390_000.;
        let mut timer = shell::Timer::default();
        let mut link = Link::default();
        timer.start(anchor, false);
        link.started(start, anchor, false);
        let mut accepted = 0;
        // Four hours, one synthetic receipt each ten seconds and two breaks.
        for n in 0..1440 {
            let second = n * 10;
            let elapsed = Duration::from_secs(second);
            let now = anchor + elapsed;
            let on_break = (3600..4200).contains(&second) || (10800..11100).contains(&second);
            if matches!(second, 3600 | 4200 | 10800 | 11100) {
                for at in [now, now + Duration::from_millis(100)] {
                    timer.pause(on_break, at);
                    link.pause(on_break, at);
                }
            }
            let id = format!("roll-{n}");
            let event = link.line(session, receipt(&id, start + elapsed.as_secs_f64()));
            if on_break {
                assert!(event.is_none());
            } else {
                let offset = event.expect("live roll").recording_offset;
                assert_eq!(offset, Some(timer.elapsed(now).as_secs_f64()));
                accepted += 1;
            }
            // A re-delivery can arrive after a reconnect, even across a break.
            assert!(
                link.line(session, receipt(&id, start + elapsed.as_secs_f64() + 11.))
                    .is_none()
            );
        }
        assert_eq!(accepted, 1350);
        assert_eq!(
            timer.elapsed(anchor + Duration::from_secs(14400)).as_secs(),
            13500
        );
    }

    #[test]
    fn foundry_events_follow_the_compacted_recording_clock() {
        let id = Uuid::new_v4();
        let mut link = Link::default();
        let anchor = Instant::now();
        link.started(100., anchor, false);
        link.pause(true, anchor + Duration::from_secs(4));
        link.pause(false, anchor + Duration::from_secs(10));
        link.pause(true, anchor + Duration::from_secs(13));
        assert!(link.line(id, receipt("early", 99.)).is_none());
        assert!(link.line(id, receipt("paused", 104.)).is_none());
        assert!(link.line(id, receipt("late", 114.)).is_none());
        let event = link
            .line(id, receipt("first", 111.5))
            .expect("live Foundry event");
        assert_eq!(event.time, 111.5);
        assert_eq!(event.recording_offset, Some(5.5));
        assert!(link.line(id, receipt("first", 112.)).is_none());
        link.pause(false, anchor + Duration::from_secs(20));
        assert_eq!(
            link.line(id, receipt("final", 121.))
                .expect("live Foundry event")
                .recording_offset,
            Some(8.)
        );
    }

    #[test]
    fn foundry_event_stays_read_only_through_merge_and_zip() -> StorageResult<()> {
        use quill_core::transfer;
        let dir = tempfile::tempdir()?;
        let campaign = campaigns::create(dir.path(), "Adventure", "Table")?;
        let library = Library {
            folder: dir.path().join(&campaign.name).join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut link = Link::default();
        link.started(100., Instant::now(), false);
        let event = link
            .line(id, receipt("roll", 103.5))
            .expect("live Foundry event");
        let mut speech = event.clone();
        speech.id = Uuid::new_v4();
        speech.time += 0.5;
        speech.recording_offset = Some(4.);
        speech.source = "Discord".into();
        speech.text = "I spent my hero point.".into();
        speech.foundry = None;
        assert!(!speech.shares_panel(&event));
        let mut feed = Feed::open(&library, id)?;
        feed.speech(&event, 0.)?;
        feed.speech(&speech, 0.)?;
        assert!(feed.correct(event.id, json!({"text":"Changed"})).is_err());
        feed.correct(speech.id, json!({"text":"Corrected"}))?;
        feed.publish_due(store::now())?;
        let rows = archive::read_complete_lines(&library.feed_path(id))?;
        let row: Value = serde_json::from_str(&rows[0])?;
        assert_eq!(row["foundry"]["kind"], "hero_point");
        assert_eq!(row["foundry"]["total"], 19);
        assert_eq!(row["foundry"]["d20"], 14);
        assert_eq!(row["foundry"]["dice"]["faces"][0]["state"], "rerolled");
        assert_eq!(row["foundry"]["dice"]["faces"][1]["value"], 14);
        assert_eq!(row["foundry"]["dieStyle"]["body"], 0x334455);
        assert_eq!(row["type"], "foundry");
        assert_eq!(row["start_ms"], 3500);
        assert_eq!(row["recording_offset_ms"], 3500);
        assert!(!rows[0].contains("received"));
        assert_eq!(serde_json::from_str::<Value>(&rows[2])?["ref"], 2);
        let mut manual = speech.clone();
        manual.id = Uuid::new_v4();
        manual.time = event.time;
        manual.recording_offset = event.recording_offset;
        let mut feed = Feed::open(&library, id)?;
        feed.insert(&manual, event.id, 0.)?;
        feed.publish_due(store::now())?;
        let mut second = Feed::open(&library, other)?;
        speech.session = other;
        speech.id = Uuid::new_v4();
        speech.session_start += 100.;
        speech.time += 100.;
        second.speech(&speech, 0.)?;
        second.publish_due(store::now())?;
        let merged = merge::sessions(
            &library,
            "Merged",
            &BTreeSet::from([id, other]),
            false,
            "mp3",
        )?;
        let transcript = library.load(false)?;
        let copy = transcript
            .display_rows(Some(merged))
            .next()
            .expect("visible row");
        assert_eq!(copy.foundry, event.foundry);
        assert_eq!(copy.audio_session_id, Some(id));
        let zip = dir.path().join("export.zip");
        library.export_zip(
            zip.clone(),
            &transcript,
            None,
            campaign,
            &ReferenceLibrary::default(),
        )?;
        let dest = dir.path().join("destination");
        let imported = transfer::import(&dest, &zip)?;
        let library = Library {
            folder: dest.join(imported.campaign.name).join(".callnotes"),
        };
        let restored = library.load(false)?;
        let lines: Vec<_> = restored.display_rows(Some(id)).collect();
        assert_eq!(lines[0].foundry, event.foundry);
        assert_eq!(lines[1].id, manual.id);
        assert_eq!(lines[2].text, "Corrected");
        Ok(())
    }
}
