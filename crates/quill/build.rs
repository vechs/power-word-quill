//! Link native platform capture and application resources.

// Source archives may be built without Git. Nix supplies the resolved revision.
fn revision() {
    use std::process::Command;
    println!("cargo:rerun-if-env-changed=PWQ_GIT_REVISION");
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let revision = std::env::var("PWQ_GIT_REVISION").ok().or_else(|| {
        for name in ["HEAD", "packed-refs", "refs/tags"]
            .into_iter()
            .map(str::to_owned)
            .chain(git(&["symbolic-ref", "-q", "HEAD"]))
        {
            if let Some(path) = git(&["rev-parse", "--git-path", &name])
                && std::path::Path::new(&path).exists()
            {
                println!("cargo:rerun-if-changed={path}");
            }
        }
        // Release jobs stamp Cargo.toml. A source build can already contain
        // a later release than the workspace version implies.
        if let Some(tags) = git(&["tag", "--merged", "HEAD", "--list", "[0-9]*.[0-9]*.[0-9]*"]) {
            let numeric = tags
                .lines()
                .filter(|t| t.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                .collect::<Vec<_>>();
            println!(
                "cargo:rustc-env=PWQ_INCLUDED_RELEASES={}",
                numeric.join(",")
            );
        }
        git(&["rev-parse", "--verify", "HEAD"])
    });
    if let Some(sha) =
        revision.filter(|s| (7..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        println!("cargo:rustc-env=PWQ_GIT_REVISION={sha}");
    }
}

// Resolve the stored ZIP members once at build time. The HTTP server can then
// borrow the corresponding slices of the embedded bytes on every request.
fn web_assets(path: &std::path::Path) {
    use std::fmt::Write;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).expect("editor bundle"))
        .expect("valid editor bundle");
    let mut code = String::from("match name {\n");
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .expect("stored asset. Run ./scripts/build.sh web again");
        assert_eq!(
            file.compression(),
            zip::CompressionMethod::Stored,
            "Rebuild the uncompressed editor with ./scripts/build.sh web"
        );
        let start = file.data_start().expect("asset data offset");
        let end = start.checked_add(file.size()).expect("valid asset size");
        writeln!(
            code,
            "{:?} => Some(&EDITOR[{start}..{end}]),",
            file.name().expect("asset name")
        )
        .expect("asset table");
    }
    code.push_str("_ => None,\n}");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("build directory"));
    std::fs::write(out.join("web_assets.rs"), code).expect("write asset table");
}

fn main() {
    revision();
    println!("cargo:rustc-check-cfg=cfg(pwq_frame_bench)");
    println!("cargo:rustc-check-cfg=cfg(pwq_knowledge_capture)");
    // Never run nested Cargo builds. Release jobs supply the same browser
    // editor to every native target. Native-only cargo builds remain usable.
    let web = std::path::Path::new("../../dist/pwq-web.zip");
    println!("cargo:rustc-check-cfg=cfg(pwq_web)");
    println!("cargo:rerun-if-changed={}", web.display());
    println!("cargo:rerun-if-env-changed=PWQ_REQUIRE_WEB");
    if web.is_file() {
        web_assets(web);
        println!("cargo:rustc-cfg=pwq_web");
    } else if std::env::var_os("PWQ_REQUIRE_WEB").is_some() {
        panic!("Missing PWQ editor template. Run ./scripts/build.sh web first.");
    }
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
        "../../platform/macos/CaptureKeys.swift",
        "../../platform/macos/ServerKeychain.swift",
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
