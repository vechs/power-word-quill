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

fn start(app: &android_activity::AndroidApp) -> Option<Arc<Client>> {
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
    let client = Arc::new(Client::start(&directory, key).ok()?);
    *MOBILE.lock().ok()? = Arc::downgrade(&client);
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let result = env.call_method(&activity, jni_str!("attachReader"), jni_sig!("()V"), &[]);
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .ok()?;
    Some(client)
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
    let client = start(&app);
    let prefs = settings();
    gpui::Application::with_platform(platform.into_rc()).run(move |cx| {
        gpui_mobile::set_system_chrome_with_navigation_bar_style(
            &SystemChromeStyle {
                status_bar_color: Some(PAGE),
                navigation_bar_color: Some(PAGE),
                status_bar_style: StatusBarContentStyle::Light,
            },
            StatusBarContentStyle::Light,
        );
        let open = cx.open_window(Default::default(), move |_, cx| {
            cx.new(move |cx| Reader::start(client, prefs, cx))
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
