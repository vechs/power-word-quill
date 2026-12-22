fn main() {
    println!("cargo:rerun-if-env-changed=POWER_WORD_QUILL_WINDOWS_RESOURCE");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if let Ok(resource) = std::env::var("POWER_WORD_QUILL_WINDOWS_RESOURCE") {
            println!("cargo:rerun-if-changed={resource}");
            println!("cargo:rustc-link-arg={resource}");
        }
    }
    println!("cargo:rerun-if-env-changed=CALL_NOTES_WHISPER_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_LIVE_WHISPER").is_some() {
        if let Some(directory) = std::env::var_os("CALL_NOTES_WHISPER_LIB_DIR") {
            println!(
                "cargo:rustc-link-search=native={}",
                directory.to_string_lossy()
            );
        }
        println!("cargo:rustc-link-lib=dylib=CallWhisper");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        }
    }
}
