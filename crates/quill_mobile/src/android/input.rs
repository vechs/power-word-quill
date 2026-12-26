//! The Activity owns the keyboard and system document picker. GPUI consumes a
//! single result on its normal foreground tick and checks the original scope.
use super::*;
use jni::sys::jlong;

type Input = (u64, Result<(String, Vec<u8>), String>);
static RESPONSE: Mutex<Option<Input>> = Mutex::new(None);

// Match JournalInput.java.
#[repr(i32)]
enum Operation {
    Single,
    Multi,
    Password,
    Import,
    Export,
    Cover,
    Markdown,
}

pub(crate) fn edit(id: u64, title: &str, value: &str, multiline: bool) -> bool {
    let operation = if multiline {
        Operation::Multi
    } else {
        Operation::Single
    };
    request(id, operation, title, value)
}

/// Markdown is an explicit operation. Never infer formatting tools from
/// multiline input, which also includes dialogue and plain comments.
pub(crate) fn markdown(id: u64, value: &str) -> bool {
    let labels = [
        "Markdown",
        "Heading",
        "Bold",
        "Italic",
        "List",
        "Callout",
        "Undo",
        "Redo",
        "Text",
        "Text is too long.",
        "Select text outside the image marker.",
    ]
    .map(tr);
    serde_json::to_string(&labels)
        .is_ok_and(|title| request(id, Operation::Markdown, &title, value))
}

pub(crate) fn token(id: u64, title: &str) -> bool {
    request(id, Operation::Password, title, "")
}

pub(crate) fn import_markdown(id: u64) -> bool {
    request(id, Operation::Import, "", "")
}

pub(crate) fn export_markdown(id: u64, name: &str, body: &str) -> bool {
    request(id, Operation::Export, name, body)
}

pub(crate) fn pick_cover(id: u64) -> bool {
    request(id, Operation::Cover, "", "")
}

pub(crate) fn take_input() -> Option<Input> {
    RESPONSE.lock().ok()?.take()
}

fn request(id: u64, operation: Operation, title: &str, value: &str) -> bool {
    bridge::with_env(|env| {
        let activity = bridge::activity(env)?;
        let title = env.new_string(title).map_err(|e| e.to_string())?;
        let value = env.new_string(value).map_err(|e| e.to_string())?;
        let result = env.call_method(
            &activity,
            jni_str!("requestInput"),
            jni_sig!("(JILjava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Long(id as jlong),
                JValue::Int(operation as i32),
                JValue::Object(&title),
                JValue::Object(&value),
            ],
        );
        env.exception_clear();
        result.map(|_| ()).map_err(|e| e.to_string())
    })
    .is_ok()
}

// SAFETY: The JNI signature matches the static declaration on QuillActivity.
// JNI references remain inside this call. Only owned data crosses threads.
#[expect(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_dev_gpui_mobile_QuillActivity_nativeInput<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
    success: jboolean,
    text: JString<'a>,
    data: JByteArray<'a>,
) {
    env.with_env(|env| -> Result<(), Error> {
        let result = if success {
            Ok((text.to_string(), env.convert_byte_array(&data)?))
        } else {
            Err(text.to_string())
        };
        if let Ok(mut slot) = RESPONSE.lock() {
            *slot = Some((id as u64, result));
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
