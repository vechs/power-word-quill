//! Native registrations exist only for explicitly assigned capture commands
//! and only for the current recording. Never monitor arbitrary key presses.
use super::*;
use crate::ui::quick::Action;

pub(super) const GROUP: &str = "Global while recording";
pub(super) const HINT: &str = "Global shortcuts use Ctrl+Shift+A–Y. Leave unassigned to disable. Changes apply to the next recording.";

pub(super) fn letter(chord: &str) -> Option<u8> {
    match chord.strip_prefix("ctrl-shift-")?.as_bytes() {
        // Reserve Ctrl+Shift+Z for editing, even for a hand-edited preference.
        &[key @ b'a'..=b'y'] => Some(key - b'a'),
        _ => None,
    }
}

impl Command {
    pub(super) fn global(self) -> Option<Action> {
        Some(match self {
            Self::MarkScene => Action::Scene,
            Self::MarkHighlight => Action::Highlight,
            Self::MarkReview => Action::Review,
            Self::CycleActor => Action::Actor,
            Self::ClearActor => Action::ClearActor,
            Self::PauseRecording => Action::Pause,
            Self::ResumeRecording => Action::Resume,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Assignment {
    action: Action,
    key: u8,
    command: &'static str,
}

impl Assignment {
    #[cfg(any(target_os = "linux", test))]
    fn portal_id(self) -> String {
        // Portal approvals can persist between sessions. Never turn a former
        // marker into a resume command by reusing a letter as its identity.
        format!("capture-{}-{}", self.command, char::from(b'a' + self.key))
    }
}

#[derive(Default)]
struct Plan {
    keys: Vec<Assignment>,
    invalid: bool,
}

fn bindings(settings: &Settings, gm: bool) -> Plan {
    let mut plan = Plan::default();
    for binding in COMMANDS {
        let Some(action) = binding.command.global() else {
            continue;
        };
        if !gm && matches!(action, Action::Actor | Action::ClearActor) {
            continue;
        }
        for (slot, chord) in binding.assigned(settings).split(' ').enumerate() {
            if chord.is_empty() {
                continue;
            }
            let key = letter(chord);
            // Recheck older settings after upgrades and across platforms.
            // Conflicts must never be decided by native registration order.
            if let Some(key) = key
                && slot < 2
                && COMMANDS
                    .iter()
                    .flat_map(|b| b.assigned(settings).split_whitespace())
                    .filter(|other| *other == chord)
                    .count()
                    == 1
            {
                plan.keys.push(Assignment {
                    action,
                    key,
                    command: binding.id,
                });
            } else {
                plan.invalid = true;
            }
        }
    }
    plan
}

fn allowed(action: Action, assigning: bool, contexts: &[gpui::KeyContext]) -> bool {
    !assigning
        && (action == Action::Pause
            || !contexts
                .iter()
                .any(|scope| scope.contains("Input") || scope.contains("PickerTrigger")))
}

fn can_dispatch(action: Action, view: &Desktop, cx: &mut Context<Desktop>) -> bool {
    // Global notifications bypass GPUI's keyboard dispatch. Ignore focus
    // retained by an inactive window while Foundry or Discord is in front.
    let Some(handle) = cx.active_window() else {
        return true;
    };
    let assigning =
        matches!(&view.dialog,Some(Dialog::Settings { recorder, .. }) if recorder.active.is_some());
    handle
        .update(cx, |_, window, _| {
            allowed(action, assigning, &window.context_stack())
        })
        .unwrap_or(false)
}

pub(in crate::ui) fn listen(
    settings: &Settings,
    session: Uuid,
    gm: bool,
    _runtime: &Handle,
    cx: &Context<Desktop>,
) -> Option<Task<()>> {
    let Plan { keys, invalid } = bindings(settings, gm);
    if (keys.is_empty() && !invalid) || std::env::var_os("CALL_NOTES_PREVIEW_HOME").is_some() {
        return None;
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    if invalid {
        let _ = tx.send(None);
    }
    #[cfg(target_os = "macos")]
    let guard = (!keys.is_empty()).then(|| native::listen(keys, tx, cx));
    #[cfg(target_os = "linux")]
    _runtime.spawn(async move {
        if !keys.is_empty() && native::listen(&keys, &tx).await.is_err() {
            let _ = tx.send(None);
        }
    });
    #[cfg(windows)]
    if !keys.is_empty() {
        std::thread::spawn(move || native::listen(&keys, &tx));
    }
    Some(cx.spawn(async move |this, cx| {
        #[cfg(target_os = "macos")]
        let _guard = guard;
        while let Some(command) = rx.recv().await {
            if this.update(cx, |v, cx| {
                if !v.live.as_ref().is_some_and(|l| l.id == session && l.started && !l.stopping) {
                    return;
                }
                if let Some(action) = command {
                    if can_dispatch(action, v, cx) {
                        v.capture_action(session, action, cx);
                    }
                } else {
                    v.error = Some(tr("A global shortcut is unavailable. Check Settings → Hotkeys and system shortcuts.").into());
                    cx.notify();
                }
            }).is_err() {
                break;
            }
        }
    }))
}

type Sender = mpsc::UnboundedSender<Option<Action>>;

#[cfg(target_os = "macos")]
mod native {
    use super::*;

    // SAFETY: CaptureKeys.swift exposes only primitive values. All calls and
    // the registration guard live on GPUI's foreground application thread.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        fn pwq_register_key(id: u32, letter: u8) -> bool;
        fn pwq_next_key() -> u32;
        fn pwq_release_keys();
    }

    pub(super) struct Registration {
        _poll: Task<()>,
    }
    impl Drop for Registration {
        fn drop(&mut self) {
            // SAFETY: Only one active recording owns this foreground guard.
            #[expect(unsafe_code)]
            unsafe {
                pwq_release_keys()
            };
        }
    }
    pub(super) fn listen(keys: Vec<Assignment>, tx: Sender, cx: &Context<Desktop>) -> Registration {
        // An old Carbon event can reach the application target after Stop.
        // Allocate fresh IDs even when the next recording uses the same keys.
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        let mut registered = BTreeMap::new();
        for Assignment { action, key, .. } in keys {
            let Ok(id) =
                NEXT_ID.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            else {
                let _ = tx.send(None);
                continue;
            };
            // SAFETY: Main thread, A–Z index, unique nonzero action ID.
            #[expect(unsafe_code)]
            let installed = unsafe { pwq_register_key(id, key) };
            if installed {
                registered.insert(id, action);
            } else {
                let _ = tx.send(None);
            }
        }
        Registration {
            _poll: cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(30))
                        .await;
                    loop {
                        // SAFETY: Foreground task with a live registration.
                        #[expect(unsafe_code)]
                        let id = unsafe { pwq_next_key() };
                        if id == 0 {
                            break;
                        }
                        if let Some(action) = registered.get(&id) {
                            let _ = tx.send(Some(*action));
                        }
                    }
                }
            }),
        }
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use windows::Win32::UI::{
        Input::KeyboardAndMouse::{
            MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
        },
        WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY},
    };
    pub(super) fn listen(keys: &[Assignment], tx: &Sender) {
        let mut registered = BTreeMap::new();
        for (i, &Assignment { action, key, .. }) in keys.iter().enumerate() {
            if tx.is_closed() {
                break;
            }
            let id = i as i32 + 1;
            // SAFETY: Thread registrations use no HWND and have distinct IDs.
            #[expect(unsafe_code)]
            let result = unsafe {
                RegisterHotKey(
                    None,
                    id,
                    MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                    u32::from(b'A' + key),
                )
            };
            if result.is_ok() {
                registered.insert(id, (action, key));
            } else {
                let _ = tx.send(None);
            }
        }
        while !registered.is_empty() && !tx.is_closed() {
            let mut message = MSG::default();
            // SAFETY: The dedicated thread owns the queue and writable MSG.
            #[expect(unsafe_code)]
            let received =
                unsafe { PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) };
            if received.as_bool() {
                if message.message != WM_HOTKEY {
                    break;
                }
                if let Some(&(action, key)) = registered.get(&(message.wParam.0 as i32))
                    && message.lParam.0 as u32
                        == (u32::from(b'A' + key) << 16 | (MOD_SHIFT | MOD_CONTROL).0)
                {
                    let _ = tx.send(Some(action));
                }
            } else {
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        for id in registered.keys() {
            // SAFETY: This is the registering thread and a successful ID.
            #[expect(unsafe_code)]
            let _ = unsafe { UnregisterHotKey(None, *id) };
        }
    }
}

#[cfg(target_os = "linux")]
mod native {
    use super::*;
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;

    fn active(
        actions: &BTreeMap<String, Action>,
        assigned: &[ashpd::desktop::global_shortcuts::Shortcut],
        tx: &Sender,
    ) -> BTreeSet<String> {
        let keys: BTreeSet<String> = assigned
            .iter()
            .filter(|s| actions.contains_key(s.id()) && !s.trigger_description().trim().is_empty())
            .map(|s| s.id().to_owned())
            .collect();
        if keys.len() != actions.len() {
            let _ = tx.send(None);
        }
        keys
    }

    pub(super) async fn listen(keys: &[Assignment], tx: &Sender) -> Result<(), ashpd::Error> {
        let portal = GlobalShortcuts::new().await?;
        if tx.is_closed() {
            return Ok(());
        }
        let session = portal.create_session(Default::default()).await?;
        let request = async {
            let mut activated = std::pin::pin!(portal.receive_activated().await?);
            let mut closed = std::pin::pin!(session.receive_closed().await?);
            let mut changed = std::pin::pin!(portal.receive_shortcuts_changed().await?);
            let mut actions = BTreeMap::new();
            let mut shortcuts = Vec::new();
            for &assignment in keys {
                let Assignment { action, key, .. } = assignment;
                let letter = char::from(b'a' + key);
                let id = assignment.portal_id();
                let trigger = format!("CTRL+SHIFT+{letter}");
                shortcuts.push(
                    NewShortcut::new(id.clone(), action.title())
                        .preferred_trigger(trigger.as_str()),
                );
                actions.insert(id, action);
            }
            let response = portal
                .bind_shortcuts(&session, &shortcuts, None, Default::default())
                .await?
                .response()?;
            let mut registered = active(&actions, response.shortcuts(), tx);
            let handle = json!(&session);
            loop {
                tokio::select! {
                    biased;
                    _ = closed.next() => break,
                    update = changed.next() => {
                        let Some(update) = update else { break };
                        if handle == update.session_handle().as_str() {
                            registered = active(&actions, update.shortcuts(), tx);
                        }
                    }
                    event = activated.next() => {
                        let Some(event) = event else { break };
                        if handle == event.session_handle().as_str()
                            && registered.contains(event.shortcut_id())
                            && let Some(&action) = actions.get(event.shortcut_id()) {
                            let _ = tx.send(Some(action));
                        }
                    }
                }
            }
            let _ = tx.send(None);
            Ok(())
        };
        let result =
            tokio::select! { biased; _ = tx.closed() => Ok(()), result = request => result };
        let _ = session.close().await;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn globals_require_explicit_nonconflicting_assignments() {
        let mut settings = Settings::default();
        assert!(bindings(&settings, true).keys.is_empty());
        let binding = COMMANDS
            .iter()
            .find(|b| b.command == Command::MarkScene)
            .expect("binding");
        assert!(binding.set(&mut settings, 0, Some("a")).is_err());
        binding
            .set(&mut settings, 0, Some("ctrl-shift-q"))
            .expect("assign");
        assert_eq!(
            bindings(&settings, true).keys,
            [Assignment {
                action: Action::Scene,
                key: 16,
                command: "MarkScene"
            }]
        );
        assert!(binding.set(&mut settings, 1, Some("ctrl-shift-q")).is_err());
        binding.set(&mut settings, 0, None).expect("reset");
        assert!(bindings(&settings, true).keys.is_empty());
    }

    #[test]
    fn loaded_preferences_do_not_bypass_conflicts_slots_or_reserved_editing() {
        let mut settings = Settings::default();
        for (id, keys) in [
            ("ResumeRecording", "ctrl-shift-p"),
            ("PauseRecording", "ctrl-shift-p"),
            ("MarkScene", "ctrl-shift-z"),
            ("MarkHighlight", "ctrl-shift-w"),
            ("Find", "ctrl-shift-w"),
            ("MarkReview", "  ctrl-shift-q"),
        ] {
            settings.hotkeys.insert(id.to_owned(), keys.to_owned());
        }
        let plan = bindings(&settings, true);
        assert!(plan.invalid && plan.keys.is_empty());
        settings
            .hotkeys
            .insert("MarkReview".into(), " ctrl-shift-q".into());
        assert_eq!(bindings(&settings, true).keys[0].action, Action::Review);
    }

    #[test]
    fn portal_identity_follows_the_action_and_gm_shortcuts_require_a_gm() {
        let mut settings = Settings::default();
        settings
            .hotkeys
            .insert("ClearActor".into(), "ctrl-shift-q".into());
        assert!(bindings(&settings, false).keys.is_empty());
        let reset = bindings(&settings, true).keys[0];
        assert_eq!(reset.action, Action::ClearActor);
        settings.hotkeys.clear();
        settings
            .hotkeys
            .insert("ResumeRecording".into(), "ctrl-shift-q ctrl-shift-w".into());
        let keys = bindings(&settings, false).keys;
        assert_ne!(reset.portal_id(), keys[0].portal_id());
        assert_ne!(keys[0].portal_id(), keys[1].portal_id());
    }

    #[test]
    fn focused_controls_protect_edits_and_pause_is_available_while_typing() {
        for input in ["Input", "PickerTrigger"] {
            let contexts = [
                gpui::KeyContext::parse("PowerWordQuill").expect("root"),
                gpui::KeyContext::parse(input).expect("control"),
            ];
            for action in [Action::Scene, Action::Review, Action::Actor, Action::Resume] {
                assert!(!allowed(action, false, &contexts));
                assert!(allowed(action, false, &contexts[..1]));
            }
            assert!(allowed(Action::Pause, false, &contexts));
            assert!(!allowed(Action::Pause, true, &contexts));
        }
        assert!(!allowed(Action::Resume, true, &[]));
    }
}
