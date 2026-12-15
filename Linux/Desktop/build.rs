fn main() {
    println!("cargo:rerun-if-env-changed=CALL_NOTES_WHISPER_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_LIVE_WHISPER").is_some() {
        if let Some(directory) = std::env::var_os("CALL_NOTES_WHISPER_LIB_DIR") {
            println!(
                "cargo:rustc-link-search=native={}",
                directory.to_string_lossy()
            );
        }
        println!("cargo:rustc-link-lib=dylib=CallWhisper");
    }
}
