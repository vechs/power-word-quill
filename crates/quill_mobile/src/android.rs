//! Native foreground lifecycle, discovery, pairing UI and Keystore bridge.
use super::*;
use gpui_mobile::{StatusBarContentStyle, SystemChromeStyle, android::jni as bridge};
use jni::{
    EnvUnowned, JValue,
    errors::{Error, ThrowRuntimeExAndDefault},
    jni_sig, jni_str,
    objects::{JByteArray, JClass, JString},
    sys::jboolean,
};
use std::sync::{Mutex, Weak};

mod audio;
mod input;
pub(super) use audio::open_recordings;
pub(super) use input::{
    edit, export_markdown, import_markdown, markdown, pick_cover, take_input, token,
};

static SERVER: Mutex<Weak<Client>> = Mutex::new(Weak::new());
static MOBILE: Mutex<Weak<Client>> = Mutex::new(Weak::new());

fn client() -> Option<Arc<Client>> {
    MOBILE.lock().ok()?.upgrade()
}

// SAFETY: Each exported callback exactly matches the static method signature
// in QuillActivity. EnvUnowned bounds every JNI reference to its call frame
// and handles unwinding. Only the thread-safe client crosses onto the UI thread.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativeActive<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    active: jboolean,
) {
    env.with_env(|_| -> Result<(), Error> {
        if let Some(c) = client() {
            c.set_active(active);
        }
        if let Some(c) = SERVER.lock().ok().and_then(|c| c.upgrade()) {
            c.set_active(active);
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// SAFETY: Signature and synchronous JNI lifetime as for nativeActive above.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativePair<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    code: JString<'a>,
    name: JString<'a>,
) {
    env.with_env(|_| -> Result<(), Error> {
        if let Some(c) = client() {
            c.pair(code.to_string(), name.to_string());
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// SAFETY: Signature and synchronous JNI lifetime as for nativeActive above.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativeNearby<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    addresses: JString<'a>,
) {
    env.with_env(|_| -> Result<(), Error> {
        if let Some(c) = client() {
            c.discovered(addresses.to_string().lines().map(str::to_owned).collect());
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// SAFETY: QuillActivity passes a local Java string. Only its owned contents
// cross the callback boundary, after explicit user confirmation.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativeApprove<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    request: JString<'a>,
) {
    env.with_env(|_| -> Result<(), Error> {
        if let Some(c) = SERVER.lock().ok().and_then(|c| c.upgrade()) {
            c.approve_desktop(request.to_string());
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

static ATTEMPT: Mutex<Option<Arc<std::sync::atomic::AtomicBool>>> = Mutex::new(None);

// SAFETY: Signature matches the Java declaration. Copy strings before the
// worker starts and keep the activity reference within this JNI frame.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativeSignIn<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    url: JString<'a>,
    user: JString<'a>,
    password: JString<'a>,
    factor: JString<'a>,
    method: JString<'a>,
    title: JString<'a>,
) {
    use quill_sync::signin;
    use std::sync::atomic::Ordering;
    env.with_env(|env| -> Result<(), Error> {
        let Some(c) = SERVER.lock().ok().and_then(|c| c.upgrade()) else {
            return Ok(());
        };
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if let Ok(mut pending) = ATTEMPT.lock()
            && let Some(old) = pending.replace(Arc::clone(&stop))
        {
            old.store(true, Ordering::Release);
        }
        let Some(base) = signin::origin(&url.to_string()) else {
            c.sign_in(String::new(), String::new());
            return Ok(());
        };
        let name = title.to_string();
        let title = (!name.trim().is_empty()).then_some(name);
        let user = user.to_string();
        let password = password.to_string();
        let factor = factor.to_string();
        let browser = match method.to_string().as_str() {
            "browser" => {
                let Ok((listener, link)) = signin::Browser::new(&base) else {
                    c.sign_in(base, String::new());
                    return Ok(());
                };
                let link = env.new_string(link)?;
                let activity = bridge::activity(env).map_err(|_| Error::NullPtr("activity"))?;
                env.call_method(
                    &activity,
                    jni_str!("openSignIn"),
                    jni_sig!("(Ljava/lang/String;)V"),
                    &[JValue::Object(&link)],
                )?;
                Some(listener)
            }
            "token" => {
                c.sign_in_named(base, password.trim().to_owned(), title);
                return Ok(());
            }
            _ => None,
        };
        c.signing_in();
        std::thread::spawn(move || {
            let token = if let Some(browser) = browser {
                browser.wait(&stop)
            } else {
                signin::password(&base, &user, &password, &factor)
            };
            if !stop.load(Ordering::Acquire) {
                c.sign_in_named(base, token.unwrap_or_default(), title);
            } else if let Ok(token) = token {
                let _ = signin::logout(&base, &token);
            }
        });
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

pub(super) fn cancel_sign_in() {
    if let Ok(mut pending) = ATTEMPT.lock()
        && let Some(old) = pending.take()
    {
        old.store(true, std::sync::atomic::Ordering::Release);
    }
}

pub(super) fn scan_desktop() -> bool {
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let result = env.call_method(&activity, jni_str!("scanDesktop"), jni_sig!("()V"), &[]);
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .is_ok()
}

pub(super) fn open_browser(link: &str) -> bool {
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let url = env.new_string(link).map_err(|e| e.to_string())?;
        let result = env.call_method(
            &activity,
            jni_str!("openSignIn"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&url)],
        );
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .is_ok()
}

fn destinations(client: &Client, selected: Option<String>) -> String {
    let servers = client.saved_servers();
    let default = selected.or_else(|| servers.preferred().map(|location| location.url));
    let saved = servers
        .custom()
        .map(quill_sync::signin::SavedServer::location)
        .collect::<Vec<_>>();
    serde_json::json!({"builtins":quill_sync::signin::locations(),"saved":saved,"selected":default})
        .to_string()
}

// SAFETY: Matches the Java static method. All arguments and the returned
// local string reference are accessed only within this JNI frame.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativeEditServer<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    url: JString<'a>,
    name: JString<'a>,
    remove: jboolean,
) -> jni::sys::jstring {
    env.with_env(|env| -> Result<jni::sys::jstring, Error> {
        let Some(client) = SERVER.lock().ok().and_then(|c| c.upgrade()) else {
            return Ok(std::ptr::null_mut());
        };
        let Some(url) = quill_sync::signin::origin(&url.to_string()) else {
            return Ok(std::ptr::null_mut());
        };
        let name = name.to_string();
        if client
            .edit_destination(&url, (!remove).then_some(name.as_str()))
            .is_err()
        {
            return Ok(std::ptr::null_mut());
        }
        Ok(env
            .new_string(destinations(&client, (!remove).then_some(url)))?
            .into_raw())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

pub(super) fn server_login() -> bool {
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let client = SERVER
            .lock()
            .ok()
            .and_then(|c| c.upgrade())
            .ok_or_else(|| "Server reader unavailable".to_owned())?;
        let config = destinations(&client, None);
        let locations = env.new_string(config).map_err(|e| e.to_string())?;
        let result = env.call_method(
            &activity,
            jni_str!("enterServer"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&locations)],
        );
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .is_ok()
}

type Clients = (
    Option<Arc<Client>>,
    Option<Arc<Client>>,
    Option<quill_sync::JournalStore>,
);
fn start(app: &android_activity::AndroidApp) -> Option<Clients> {
    let directory = app.internal_data_path()?.join("reader");
    let key = bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let key = env
            .call_method(&activity, jni_str!("localKey"), jni_sig!("()[B"), &[])
            .and_then(|val| val.l())
            .and_then(|val| JByteArray::cast_local(env, val))
            .and_then(|val| env.convert_byte_array(val));
        env.exception_clear();
        key.ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| "Key unavailable".to_owned())
    })
    .ok()?;
    let client = Client::start(&directory, key).ok().map(Arc::new);
    let server = Client::start_server(&directory, key).ok().map(Arc::new);
    *MOBILE.lock().ok()? = client.as_ref().map(Arc::downgrade).unwrap_or_default();
    *SERVER.lock().ok()? = server.as_ref().map(Arc::downgrade).unwrap_or_default();
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let result = env.call_method(&activity, jni_str!("attachReader"), jni_sig!("()V"), &[]);
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .ok()?;
    Some((
        client,
        server,
        quill_sync::JournalStore::open(&directory, &key).ok(),
    ))
}

pub(super) fn invitation(scan: bool) -> bool {
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let result = env.call_method(
            &activity,
            jni_str!("enterInvitation"),
            jni_sig!("(Z)V"),
            &[JValue::Bool(scan)],
        );
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .is_ok()
}

pub(super) fn save(settings: Preferences) {
    let _ = bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let result = env.call_method(
            &activity,
            jni_str!("saveReaderPreferences"),
            jni_sig!("(I)V"),
            &[JValue::Int(settings.encode())],
        );
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    });
}

pub(super) fn language() -> String {
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let value = env
            .call_method(
                &activity,
                jni_str!("readerLanguage"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )
            .and_then(|v| v.l())
            .and_then(|v| JString::cast_local(env, v))
            .map(|v| v.to_string());
        env.exception_clear();
        value.map_err(|e| e.to_string())
    })
    .unwrap_or_default()
}

fn settings() -> Preferences {
    let bits = bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let result = env.call_method(
            &activity,
            jni_str!("readerPreferences"),
            jni_sig!("()I"),
            &[],
        );
        env.exception_clear();
        result.and_then(|val| val.i()).map_err(|e| e.to_string())
    })
    .unwrap_or_default();
    Preferences::decode(bits)
}

// SAFETY: android-activity requires this single unmangled Rust entry point in the cdylib.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    bridge::install_panic_hook();
    bridge::init_platform(&app);
    let Some(platform) = bridge::shared_platform() else {
        return;
    };
    let (client, server, journal) = start(&app).unwrap_or_default();
    let local_plugins = app
        .internal_data_path()
        .map(|p| appearance::DevicePlugins::open(&p.join("plugins")))
        .unwrap_or_default();
    let prefs = settings();
    gpui::Application::with_platform(platform.into_rc())
        .with_assets(quill_ui::Assets)
        .run(move |cx| {
            gpui_base::init(cx);
            let open = cx.open_window(Default::default(), move |_, cx| {
                cx.new(move |cx| {
                    let mut reader = Reader::start(client, prefs, cx);
                    reader.device_plugins = local_plugins;
                    reader.alternate = server;
                    reader.journal_store = journal;
                    if !reader.state.paired
                        && reader.alternate.as_ref().is_some_and(|c| c.state().paired)
                    {
                        reader.goto(Page::Server);
                        reader.goto(Page::Campaigns);
                    }
                    reader
                })
            });
            cx.spawn(async move |cx| {
                if open.await.is_err() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
}

// Android has the correct emoji font for this OS. Cache only the fixed palette.
pub(super) fn emoji(index: usize) -> Option<Arc<gpui::Image>> {
    static ICONS: [std::sync::OnceLock<Option<Arc<gpui::Image>>>; quill_sync::REACTIONS.len()] =
        [const { std::sync::OnceLock::new() }; quill_sync::REACTIONS.len()];
    ICONS
        .get(index)?
        .get_or_init(|| {
            bridge::with_env(|env| {
                let activity = bridge::activity(env)?;
                let value = env
                    .new_string(quill_sync::REACTIONS[index])
                    .map_err(|e| e.to_string())?;
                let png = env
                    .call_method(
                        &activity,
                        jni_str!("emojiIcon"),
                        jni_sig!("(Ljava/lang/String;)[B"),
                        &[JValue::Object(&value)],
                    )
                    .and_then(|v| v.l())
                    .and_then(|v| JByteArray::cast_local(env, v))
                    .and_then(|v| env.convert_byte_array(v));
                env.exception_clear();
                png.map_err(|e| e.to_string())
            })
            .ok()
            .filter(|v| !v.is_empty())
            .map(|v| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, v)))
        })
        .as_ref()
        .map(Arc::clone)
}

static BACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// SAFETY: This matches the static no-argument nativeBack method. Neither JNI
// reference leaves its frame. The GPUI thread consumes the flag on its next tick.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativeBack<'a>(
    _: EnvUnowned<'a>,
    _: JClass<'a>,
) {
    BACK.store(true, std::sync::atomic::Ordering::Release);
}

pub(super) fn take_back() -> bool {
    BACK.swap(false, std::sync::atomic::Ordering::AcqRel)
}

pub(super) fn background() {
    let _ = bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let result = env.call_method(&activity, jni_str!("leaveReader"), jni_sig!("()V"), &[]);
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    });
}

pub(super) fn set_theme(palette: quill_design::Palette, light: bool, cx: &mut gpui::App) {
    let appearance = if light {
        gpui_base::ThemeAppearance::Light
    } else {
        gpui_base::ThemeAppearance::Dark
    };
    quill_ui::apply_theme(palette, appearance, cx);
    let style = if quill_design::transcript::strongest(palette.paper) == 0 {
        StatusBarContentStyle::Dark
    } else {
        StatusBarContentStyle::Light
    };
    gpui_mobile::set_system_chrome_with_navigation_bar_style(
        &SystemChromeStyle {
            status_bar_color: Some(palette.paper),
            navigation_bar_color: Some(palette.paper),
            status_bar_style: style,
        },
        style,
    );
}
