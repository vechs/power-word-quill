//! Link native platform capture and application resources.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        mac_capture();
    }
    println!("cargo:rerun-if-env-changed=POWER_WORD_QUILL_WINDOWS_RESOURCE");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && let Ok(resource) = std::env::var("POWER_WORD_QUILL_WINDOWS_RESOURCE")
    {
        println!("cargo:rerun-if-changed={resource}");
        println!("cargo:rustc-link-arg={resource}");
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

// Link the picker into the process that owns the window and the stream.
// Picker grants cannot be reconstructed in a separately launched helper.
fn mac_capture() {
    use std::{env, path::PathBuf, process::Command};
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo must set OUT_DIR"));
    let sources = [
        "../../platform/macos/MacCapture.swift",
        "../../platform/macos/AudioNormalizer.swift",
        "../../platform/macos/DiscordCaptureSource.swift",
    ];
    for source in sources {
        println!("cargo:rerun-if-changed={source}");
    }
    let status = Command::new("swiftc")
        .args([
            "-parse-as-library",
            "-O",
            "-whole-module-optimization",
            "-static",
            "-emit-library",
            "-target",
            "arm64-apple-macosx15.0",
            "-module-name",
            "QuillCapture",
            "-module-cache-path",
        ])
        .arg(out.join("swift-modules"))
        .args(sources)
        .arg("-o")
        .arg(out.join("libQuillCapture.a"))
        .status()
        .expect("Apple Swift compiler required for the macOS capture picker");
    assert!(status.success(), "Could not build the macOS picker");
    let swift = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .expect("Could not run xcrun to locate swiftc");
    assert!(swift.status.success(), "xcrun could not find swiftc");
    let tool = PathBuf::from(
        std::str::from_utf8(&swift.stdout)
            .expect("swiftc path must be UTF-8")
            .trim(),
    );
    let runtime = tool
        .ancestors()
        .nth(2)
        .expect("Expected swiftc under the toolchain bin directory")
        .join("lib/swift/macosx");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={}", runtime.display());
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    // Xcode can emit @rpath references even for system Swift libraries.
    // Cargo's test binaries run outside the app bundle, without a Swift launcher.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=QuillCapture");
}
