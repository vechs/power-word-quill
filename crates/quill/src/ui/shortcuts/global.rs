//! Native registrations exist only for explicitly assigned capture commands
//! and only for the current recording. Never monitor arbitrary key presses.
use super::*;
use crate::ui::quick::Action;

pub(super) const GROUP: &str = "Global while recording";
pub(super) const HINT: &str = "Global shortcuts use Ctrl+Shift+A–Z. Leave unassigned to disable. Changes apply to the next recording.";

pub(super) fn letter(chord: &str) -> Option<u8> {
    match chord.strip_prefix("ctrl-shift-")?.as_bytes() {
        &[key @ b'a'..=b'z'] => Some(key - b'a'),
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
            Self::PauseRecording => Action::Pause,
            Self::ResumeRecording => Action::Resume,
            _ => return None,
        })
    }
}

fn bindings(settings: &Settings) -> Vec<(Action, u8)> {
    COMMANDS
        .iter()
        .flat_map(|b| {
            b.assigned(settings)
                .split_whitespace()
                .filter_map(|chord| Some((b.command.global()?, letter(chord)?)))
        })
        .collect()
}

pub(in crate::ui) fn listen(
    settings: &Settings,
    session: Uuid,
    _runtime: &Handle,
    cx: &Context<Desktop>,
) -> Option<Task<()>> {
    let keys = bindings(settings);
    if keys.is_empty() || std::env::var_os("CALL_NOTES_PREVIEW_HOME").is_some() {
        return None;
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    #[cfg(target_os = "macos")]
    let guard = native::listen(keys, tx, cx);
    #[cfg(target_os = "linux")]
    _runtime.spawn(async move {
        if native::listen(&keys, &tx).await.is_err() {
            let _ = tx.send(None);
        }
    });
    #[cfg(windows)]
    std::thread::spawn(move || native::listen(&keys, &tx));
    Some(cx.spawn(async move |this, cx| {
        #[cfg(target_os = "macos")]
        let _guard = guard;
        while let Some(command) = rx.recv().await {
            if this.update(cx, |v, cx| {
                if !v.live.as_ref().is_some_and(|l| l.id == session && l.started && !l.stopping) {
                    return;
                }
                if let Some(action) = command {
                    v.capture_action(session, action, cx);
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
    pub(super) fn listen(
        keys: Vec<(Action, u8)>,
        tx: Sender,
        cx: &Context<Desktop>,
    ) -> Registration {
        for (i, &(_, key)) in keys.iter().enumerate() {
            // SAFETY: Main thread, A–Z index, unique nonzero action ID.
            #[expect(unsafe_code)]
            let installed = unsafe { pwq_register_key(i as u32 + 1, key) };
            if !installed {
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
                        let Some(index) = id.checked_sub(1) else {
                            break;
                        };
                        if let Some((action, _)) = keys.get(index as usize) {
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
    pub(super) fn listen(keys: &[(Action, u8)], tx: &Sender) {
        let mut registered = BTreeMap::new();
        for (i, &(action, key)) in keys.iter().enumerate() {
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
                registered.insert(id, action);
            } else {
                let _ = tx.send(None);
            }
        }
        while !tx.is_closed() {
            let mut message = MSG::default();
            // SAFETY: The dedicated thread owns the queue and writable MSG.
            #[expect(unsafe_code)]
            let received =
                unsafe { PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) };
            if received.as_bool() {
                if let Some(&action) = registered.get(&(message.wParam.0 as i32)) {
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

    pub(super) async fn listen(keys: &[(Action, u8)], tx: &Sender) -> Result<(), ashpd::Error> {
        let portal = GlobalShortcuts::new().await?;
        let session = portal.create_session(Default::default()).await?;
        let request = async {
            let mut activated = std::pin::pin!(portal.receive_activated().await?);
            let mut closed = std::pin::pin!(session.receive_closed().await?);
            let mut actions = BTreeMap::new();
            let mut shortcuts = Vec::new();
            for &(action, key) in keys {
                let letter = char::from(b'a' + key);
                let id = format!("capture-{letter}");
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
            let registered = response.shortcuts();
            if registered.len() != actions.len() {
                let _ = tx.send(None);
            }
            let handle = json!(&session);
            loop {
                tokio::select! {
                    _ = closed.next() => break,
                    event = activated.next() => {
                        let Some(event) = event else { break };
                        if handle == event.session_handle().as_str()
                            && registered.iter().any(|r| r.id() == event.shortcut_id())
                            && let Some(&action) = actions.get(event.shortcut_id()) {
                            let _ = tx.send(Some(action));
                        }
                    }
                }
            }
            let _ = tx.send(None);
            Ok(())
        };
        let result = tokio::select! { _ = tx.closed() => Ok(()), result = request => result };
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
        assert!(bindings(&settings).is_empty());
        let binding = COMMANDS
            .iter()
            .find(|b| b.command == Command::MarkScene)
            .expect("binding");
        assert!(binding.set(&mut settings, 0, Some("a")).is_err());
        binding
            .set(&mut settings, 0, Some("ctrl-shift-q"))
            .expect("assign");
        assert_eq!(bindings(&settings), [(Action::Scene, 16)]);
        assert!(binding.set(&mut settings, 1, Some("ctrl-shift-q")).is_err());
        binding.set(&mut settings, 0, None).expect("reset");
        assert!(bindings(&settings).is_empty());
    }
}
