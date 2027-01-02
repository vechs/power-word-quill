//! Keep the device token and authenticated HTTP client out of Android's
//! media service. One foreground dialog can hold playback access at a time.
use super::*;
use jni::sys::{jint, jlong};
use quill_sync::Recordings;
use std::sync::atomic::{AtomicI64, Ordering};

static NEXT: AtomicI64 = AtomicI64::new(1);
static PLAYER: Mutex<Option<Player>> = Mutex::new(None);

struct Player {
    id: jlong,
    request: Option<(String, String)>,
    audio: Option<Arc<Recordings>>,
}

fn close(id: jlong) {
    if let Ok(mut slot) = PLAYER.lock()
        && slot.as_ref().is_some_and(|s| s.id == id)
    {
        *slot = None;
    }
}

pub(crate) fn open_recordings(account: &str, session: &str) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut slot) = PLAYER.lock() {
        *slot = Some(Player {
            id,
            request: Some((account.into(), session.into())),
            audio: None,
        });
    }
    let labels = [
        "Audio track",
        "Recording position",
        "Session audio",
        "Looking for shared audio…",
        "Close",
        "Audio unavailable. Check access and reopen.",
        "No audio has been shared for this session.",
        "Loading audio…",
        quill_design::transcript::BUFFERING_LABEL,
        "Play",
        "Pause",
        "Audio is in use. Try again.",
        "Cannot play this track. Check access or try another format.",
        "Microphone room",
        "Switching tracks in this room keeps your position.",
        "This take ends earlier. Starting at the beginning.",
    ]
    .into_iter()
    .map(|key| (key, tr(key)))
    .collect::<std::collections::BTreeMap<_, _>>();
    if bridge::with_env(|env| {
        let labels = env
            .new_string(serde_json::to_string(&labels).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let activity = bridge::activity(env)?;
        let result = env.call_method(
            &activity,
            jni_str!("openRecordings"),
            jni_sig!("(JLjava/lang/String;)V"),
            &[JValue::Long(id), JValue::Object(&labels)],
        );
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .is_err()
    {
        close(id);
    }
}

// The Java decoder thread may be delayed by the network. Never hold a mutex
// during a fetch, and never deliver a response to a later dialog.
fn load(id: jlong) -> Option<String> {
    let (account, session) = PLAYER.lock().ok()?.as_mut()?.take_request(id)?;
    let server = SERVER.lock().ok()?.upgrade()?;
    let audio = server.recordings(account, session).ok()?;
    let mut slot = PLAYER.lock().ok()?;
    let player = slot.as_mut().filter(|s| s.id == id && audio.active())?;
    let list = serde_json::to_string(&audio.review_tracks().collect::<Vec<_>>()).ok()?;
    player.audio = Some(Arc::new(audio));
    Some(list)
}

impl Player {
    fn take_request(&mut self, id: jlong) -> Option<(String, String)> {
        if self.id != id {
            return None;
        }
        self.request.take()
    }
}

fn current(id: jlong) -> Option<Arc<Recordings>> {
    let slot = PLAYER.lock().ok()?;
    let audio = slot.as_ref().filter(|s| s.id == id)?.audio.as_ref()?;
    audio.active().then(|| Arc::clone(audio))
}

// SAFETY: Matches RecordingPlayer.nativeTracks. Only the returned local Java
// string leaves this frame. The worker receives no JNI references.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_RecordingPlayer_nativeTracks<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
) -> JString<'a> {
    env.with_env(|env| env.new_string(load(id).unwrap_or_default()))
        .resolve::<ThrowRuntimeExAndDefault>()
}

// SAFETY: Matches RecordingPlayer.nativeRead. The byte array is allocated on
// the calling Java thread, bounded by the server client's maximum block size.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_RecordingPlayer_nativeRead<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
    index: jint,
    offset: jlong,
) -> JByteArray<'a> {
    env.with_env(|env| -> Result<_, Error> {
        if let Some(audio) = current(id)
            && let Ok(bytes) = audio.read_at(index as usize, offset as u64)
            && current(id).is_some()
        {
            return env.byte_array_from_slice(&bytes);
        }
        Ok(JByteArray::null())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// SAFETY: Matches the static Java method. No JNI reference is retained.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_RecordingPlayer_nativeValid<'a>(
    _: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
) -> jboolean {
    current(id).is_some()
}

// SAFETY: Matches the static Java method and invalidates only the calling dialog.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_RecordingPlayer_nativeClose<'a>(
    _: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
) {
    close(id)
}
