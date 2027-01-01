//! Run the installed binary in helper mode, before GPUI or capture starts.
//! Only the helper owns the staging directory. EOF before approval cancels it.
use quill_core::releases::Release;
#[cfg(any(target_os = "macos", windows))]
use std::io::Seek;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    time::Duration,
};

const API: &str = "https://api.github.com/repos/vechs/power-word-quill/releases/latest";
const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

fn invalid() -> io::Error {
    io::Error::other("Cannot install this update")
}

pub(crate) fn check() -> io::Result<Option<Release>> {
    let mut response = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent()
        .get(API)
        .header("User-Agent", "Power-Word-Quill")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(io::Error::other)?;
    if !response.status().is_success() {
        return Err(invalid());
    }
    let data = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(io::Error::other)?;
    Release::newer(
        &serde_json::from_slice(&data)?,
        quill_core::releases::update_baseline(
            env!("CARGO_PKG_VERSION"),
            option_env!("PWQ_INCLUDED_RELEASES")
                .unwrap_or_default()
                .split(','),
        ),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

pub(crate) mod compatibility;

// The helper owns stdout. Increasing percentages describe the archive
// transfer only. A separate marker follows package and loader validation.
// Require a start marker so a previous helper's single ready byte (1)
// cannot be mistaken for progress while both processes wait on their pipes.
const START: u8 = 0;
const READY: u8 = 0xff;

fn send_status(value: u8) -> io::Result<()> {
    let mut pipe = io::stdout().lock();
    pipe.write_all(&[value])?;
    pipe.flush()
}

fn wait_until_ready(mut pipe: impl Read, mut progress: impl FnMut(u8)) -> io::Result<()> {
    let mut status = [0];
    pipe.read_exact(&mut status)?;
    if status[0] != START {
        return Err(invalid());
    }
    let mut previous = 0;
    loop {
        pipe.read_exact(&mut status)?;
        match status[0] {
            READY if previous == 100 => return Ok(()),
            value @ 1..=100 if value > previous => {
                previous = value;
                progress(value);
            }
            _ => return Err(invalid()),
        }
    }
}

// Keep a writable pipe until the UI has flushed drafts and checked for active work.
pub(crate) struct Pending(ChildStdin);
impl Pending {
    pub(crate) fn prepare(release: &Release, progress: impl FnMut(u8)) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .args(["--prepare-update", release.version()])
            .arg(std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let pipe = child.stdout.take().ok_or_else(invalid)?;
        if wait_until_ready(pipe, progress).is_err() {
            drop(child.stdin.take());
            child.wait()?;
            return Err(invalid());
        }
        let permission = child.stdin.take().ok_or_else(invalid)?;
        // Dropping the pending update closes the pipe. Reap the cancelled
        // helper off the UI thread, including when Settings has closed.
        std::thread::Builder::new().spawn(move || {
            let _ = child.wait();
        })?;
        Ok(Self(permission))
    }

    pub(crate) fn approve(mut self) -> io::Result<()> {
        self.0.write_all(&[1])
    }
}

#[cfg(target_os = "macos")]
const EXECUTABLE: &str = "Contents/MacOS/PowerWordQuill";
#[cfg(target_os = "linux")]
const EXECUTABLE: &str = "power-word-quill";
#[cfg(windows)]
const EXECUTABLE: &str = "power-word-quill.exe";

fn package_name() -> String {
    #[cfg(target_os = "macos")]
    {
        "Power Word Quill.app".into()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let cpu = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "amd64"
        };
        format!("power-word-quill-{}-{cpu}", std::env::consts::OS)
    }
}

// Never try to replace a Cargo target, Nix store path or arbitrary bin directory.
fn installation(exe: &Path) -> io::Result<PathBuf> {
    let root = exe
        .ancestors()
        .nth(Path::new(EXECUTABLE).components().count())
        .ok_or_else(invalid)?;
    if root.join(EXECUTABLE) != exe || !root.is_absolute() {
        return Err(invalid());
    }
    #[cfg(target_os = "macos")]
    if root.extension().is_none_or(|v| v != "app") || !root.join("Contents/Info.plist").is_file() {
        return Err(invalid());
    }
    #[cfg(not(target_os = "macos"))]
    if root.file_name() != Some(std::ffi::OsStr::new(&package_name()))
        || fs::read_to_string(root.join("VERSION"))?.trim() != env!("CARGO_PKG_VERSION")
    {
        return Err(invalid());
    }
    Ok(root.to_owned())
}

fn stage(release: &Release, destination: &Path) -> io::Result<()> {
    if release.bytes() > MAX_ARCHIVE {
        return Err(invalid());
    }
    let client = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(4)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        .timeout_global(Some(Duration::from_secs(900)))
        .build()
        .new_agent();
    let mut response = client
        .get(release.download())
        .header("User-Agent", "Power-Word-Quill")
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(io::Error::other)?;
    if response.status() != 200 {
        return Err(invalid());
    }
    let source = response.body_mut().as_reader();
    // Never require elevated mount privileges or put the archive on persistent storage.
    #[cfg(target_os = "linux")]
    if let Ok(mut file) = tempfile::tempfile_in("/dev/shm") {
        release.copy_verified_with_progress(source, &mut file, send_status)?;
        io::Seek::rewind(&mut file)?;
        return unpack(file, destination);
    }
    #[cfg(target_os = "macos")]
    if let Some(volume) = RamVolume::mount(release.bytes()) {
        let mut file = tempfile::tempfile_in(volume.0.path())?;
        release.copy_verified_with_progress(source, &mut file, send_status)?;
        io::Seek::rewind(&mut file)?;
        return unpack(file, destination);
    }
    // Ordinary macOS accounts cannot always mount tmpfs. Use the helper's own
    // bounded memory in that case, and on Windows where tmpfs is unavailable.
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(release.bytes() as usize)
        .map_err(io::Error::other)?;
    release.copy_verified_with_progress(source, &mut bytes, send_status)?;
    unpack(io::Cursor::new(bytes), destination)
}

#[cfg(target_os = "macos")]
struct RamVolume(tempfile::TempDir);

#[cfg(target_os = "macos")]
impl RamVolume {
    fn mount(bytes: u64) -> Option<Self> {
        let volume = tempfile::tempdir().ok()?;
        Command::new("/sbin/mount_tmpfs")
            .stdout(Stdio::null())
            .args([
                "-o",
                "nobrowse,nosuid,nodev,noexec",
                "-s",
                &(bytes + 8 * 1024 * 1024).to_string(),
            ])
            .arg(volume.path())
            .status()
            .ok()?
            .success()
            .then(|| Self(volume))
    }
}
#[cfg(target_os = "macos")]
impl Drop for RamVolume {
    fn drop(&mut self) {
        let _ = Command::new("/sbin/umount")
            .stdout(Stdio::null())
            .arg(self.0.path())
            .status();
    }
}

#[cfg(not(target_os = "linux"))]
fn unpack(input: impl Read + Seek, destination: &Path) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(input)?;
    if zip.len() > 32_768 {
        return Err(invalid());
    }
    let mut remaining = 4 * MAX_ARCHIVE;
    let package = package_name();
    for i in 0..zip.len() {
        let mut item = zip.by_index(i)?;
        let name = item.enclosed_name().ok_or_else(invalid)?;
        if !name.starts_with(&package)
            || item.is_symlink()
            || name
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || item.name()?.contains([':', '\\'])
        {
            return Err(invalid());
        }
        let path = destination.join(name);
        if item.is_dir() {
            fs::create_dir_all(path)?;
            continue;
        }
        let size = item.size();
        remaining = remaining.checked_sub(size).ok_or_else(invalid)?;
        fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
        let mut out = fs::File::create_new(path)?;
        if io::copy(&mut item.by_ref().take(size + 1), &mut out)? != size {
            return Err(invalid());
        }
        #[cfg(unix)]
        if item.unix_mode().unwrap_or(0) & 0o111 != 0 {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn unpack(mut input: impl Read, destination: &Path) -> io::Result<()> {
    let mut tar = Command::new("/usr/bin/tar")
        .stdout(Stdio::null())
        .args([
            "--extract",
            "--gzip",
            "--no-same-owner",
            "--no-same-permissions",
            "--file",
            "-",
        ])
        .arg("--directory")
        .arg(destination)
        .arg(package_name())
        .env_remove("TAR_OPTIONS")
        .stdin(Stdio::piped())
        .spawn()?;
    let result = io::copy(&mut input, &mut tar.stdin.take().ok_or_else(invalid)?);
    if !tar.wait()?.success() {
        return Err(invalid());
    }
    result?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn validate(installed: &Path, candidate: &Path, version: &str) -> io::Result<()> {
    for (key, expected) in [
        ("CFBundleIdentifier", "local.powerwordquill"),
        ("CFBundleExecutable", "PowerWordQuill"),
        ("CFBundleShortVersionString", version),
    ] {
        let field = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw"])
            .arg(candidate.join("Contents/Info.plist"))
            .output()?;
        if !field.status.success() || String::from_utf8_lossy(&field.stdout).trim() != expected {
            return Err(invalid());
        }
    }
    verify_mac_signature(installed, candidate, MacIdentity::App)?;
    let media = "Contents/MacOS/power-word-quill-media";
    verify_mac_signature(
        &installed.join(media),
        &candidate.join(media),
        MacIdentity::Media,
    )
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
enum MacIdentity {
    App,
    Media,
}

#[cfg(target_os = "macos")]
impl MacIdentity {
    fn identifier(self) -> &'static str {
        match self {
            Self::App => "local.powerwordquill",
            Self::Media => "local.powerwordquill.media",
        }
    }
}

// The AVFoundation helper has a separate identity. Verifying the outer
// signature alone does not compare it to the helper on the user's machine.
#[cfg(target_os = "macos")]
fn verify_mac_signature(installed: &Path, candidate: &Path, part: MacIdentity) -> io::Result<()> {
    let identity = Command::new("/usr/bin/codesign")
        .args(["-dv", "-r-"])
        .arg(installed)
        .output()?;
    if !identity.status.success() {
        return Err(invalid());
    }
    let mut verify = Command::new("/usr/bin/codesign");
    verify
        .stdout(Stdio::null())
        .args(["--verify", "--deep", "--strict"]);
    // codesign writes the requirement to stdout and signature metadata to stderr.
    let details = format!(
        "{}\n{}",
        String::from_utf8_lossy(&identity.stderr),
        String::from_utf8_lossy(&identity.stdout)
    );
    let requirement = mac_update_requirement(&details, part)?;
    verify.arg(format!("-R={requirement}"));
    if !verify.arg(candidate).status()?.success() {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn mac_update_requirement(identity: &str, part: MacIdentity) -> io::Result<String> {
    let field = |prefix: &str| {
        identity
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .filter(|value| !value.is_empty())
            .ok_or_else(invalid)
    };
    let identifier = part.identifier();
    if field("Identifier=")? != identifier {
        return Err(invalid());
    }
    let team = field("TeamIdentifier=")?;
    if team == "not set" && identity.lines().any(|line| line == "Signature=adhoc") {
        // An ad hoc requirement pins one executable hash. Permit the initial
        // transition to a signed release after the archive and signature checks.
        return Ok(format!(r#"identifier "{identifier}""#));
    }
    let designated = field("designated => ")?;
    if team == "not set" {
        return Ok(format!(r#"({designated}) and identifier "{identifier}""#));
    }
    if !team.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(invalid());
    }
    Ok(format!(
        r#"({designated}) and anchor apple generic and identifier "{identifier}" and certificate leaf[subject.OU] = "{team}""#
    ))
}

#[cfg(not(target_os = "macos"))]
fn validate(_: &Path, candidate: &Path, version: &str) -> io::Result<()> {
    if !candidate.symlink_metadata()?.is_dir()
        || !candidate.join(EXECUTABLE).symlink_metadata()?.is_file()
        || fs::read_to_string(candidate.join("VERSION"))?.trim() != version
    {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(unix)]
fn swap(current: &Path, candidate: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        current,
        CWD,
        candidate,
        RenameFlags::EXCHANGE,
    )?)
}

#[cfg(unix)]
fn launch(current: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if !Command::new("/usr/bin/open")
        .arg(current)
        .status()?
        .success()
    {
        return Err(invalid());
    }
    #[cfg(target_os = "linux")]
    Command::new(current.join(EXECUTABLE)).spawn()?;
    Ok(())
}

#[cfg(unix)]
fn replace(
    current: &Path,
    candidate: &Path,
    restart: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    swap(current, candidate)?;
    if let Err(err) = restart(current) {
        swap(current, candidate)?;
        return Err(err);
    }
    Ok(())
}

pub(crate) fn run() -> io::Result<()> {
    let installed = installation(&std::env::current_exe()?)?;
    let parent = installed.parent().ok_or_else(invalid)?;
    #[cfg(unix)]
    let owner = rustix::process::getppid().ok_or_else(invalid)?;
    let original = fs::File::open(installed.join(EXECUTABLE))?;
    #[cfg(unix)]
    original.try_lock().map_err(io::Error::other)?;
    // Re-resolve the stable asset ourselves. No command line can supply an
    // arbitrary archive, hash, target path or script for this process to run.
    let release = check()?.ok_or_else(invalid)?;
    if std::env::args().nth(2).as_deref() != Some(release.version()) {
        return Err(invalid());
    }
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let temp = builder.prefix(".pwq-install-").tempdir_in(parent)?;
    let candidate = temp.path().join(package_name());
    send_status(START)?;
    stage(&release, temp.path())?;
    validate(&installed, &candidate, release.version())?;
    // Check the loader and compiled version without starting capture or the UI.
    let probe = Command::new(candidate.join(EXECUTABLE))
        .arg("--version")
        .output()?;
    if !probe.status.success()
        || String::from_utf8_lossy(&probe.stdout).trim()
            != format!("Power Word Quill {}", release.version())
    {
        return Err(invalid());
    }
    send_status(READY)?;
    let mut decision = [0; 1];
    io::stdin().read_exact(&mut decision)?;
    if decision != [1] {
        return Err(invalid());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let start = std::time::Instant::now();
        while rustix::process::getppid() == Some(owner) {
            if start.elapsed() >= TIMEOUT {
                return Err(invalid());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let result = (|| {
            let live = installed.join(EXECUTABLE).metadata()?;
            let prior = original.metadata()?;
            if (live.dev(), live.ino()) != (prior.dev(), prior.ino()) {
                return Err(invalid());
            }
            replace(&installed, &candidate, launch)
        })();
        if result.is_err() {
            // If rollback itself failed, the old package is still in staging.
            if candidate
                .join(EXECUTABLE)
                .metadata()
                .is_ok_and(|m| Some(m.ino()) == original.metadata().ok().map(|o| o.ino()))
            {
                let _backup = temp.keep();
            }
            launch(&installed)?;
        }
        result
    }
    #[cfg(windows)]
    {
        // Windows locks running executables. A system process must finish the
        // swap after both PWQ processes have released their DLLs.
        drop(original);
        let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or_else(invalid)?)
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        Command::new(shell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("../../../platform/windows/install-update.ps1"),
            ])
            .current_dir(parent)
            .env("PWQ_INSTALL", &installed)
            .env("PWQ_STAGE", temp.path())
            .env("PWQ_CANDIDATE", &candidate)
            .env("PWQ_HELPER", std::process::id().to_string())
            .env("PWQ_PARENT", std::env::args().nth(3).ok_or_else(invalid)?)
            .spawn()?;
        let _backup = temp.keep();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_updates_preserve_signing_requirements_except_for_ad_hoc_hashes() -> io::Result<()> {
        for part in [MacIdentity::App, MacIdentity::Media] {
            let id = part.identifier();
            let rule =
                |fields: &str| mac_update_requirement(&format!("Identifier={id}\n{fields}"), part);
            let adhoc = "Signature=adhoc\nTeamIdentifier=not set\n# designated => cdhash H\"00\"";
            assert_eq!(rule(adhoc)?, format!("identifier \"{id}\""));
            let signed = "TeamIdentifier=TESTTEAM42\ndesignated => anchor apple generic";
            let signed_rule = rule(signed)?;
            assert!(signed_rule.starts_with("(anchor apple generic) and anchor apple generic"));
            assert!(signed_rule.contains(&format!("identifier \"{id}\"")));
            assert!(signed_rule.contains("certificate leaf[subject.OU] = \"TESTTEAM42\""));
            let local = "TeamIdentifier=not set\ndesignated => certificate leaf = H\"00\"";
            assert_eq!(
                rule(local)?,
                format!("(certificate leaf = H\"00\") and identifier \"{id}\"")
            );
            for invalid in [
                "",
                "Signature=adhoc",
                "TeamIdentifier=not set",
                "TeamIdentifier=TEAM",
                "TeamIdentifier=TEAM or true\ndesignated => true",
            ] {
                assert!(rule(invalid).is_err());
            }
            assert!(mac_update_requirement(&format!("Identifier=other\n{adhoc}"), part).is_err());
        }
        Ok(())
    }

    #[test]
    fn archive_progress_cannot_approve_an_unvalidated_package() -> io::Result<()> {
        for events in [
            &[READY][..],
            &[1],
            &[START, 100],
            &[START, READY],
            &[START, 90, 12, 100, READY],
            &[START, 101, READY],
        ] {
            assert!(wait_until_ready(events, |_| {}).is_err());
        }
        let mut values = Vec::new();
        wait_until_ready(&[START, 4, 31, 100, READY][..], |v| values.push(v))?;
        assert_eq!(values, [4, 31, 100]);
        Ok(())
    }

    #[test]
    fn source_and_unrelated_installations_are_never_replaced() {
        assert!(installation(Path::new("target/debug/power-word-quill")).is_err());
        assert!(installation(Path::new("/usr/bin/power-word-quill")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn swap_reverts_a_failed_restart_and_cleans_the_old_package() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let current = dir.path().join("Power Word Quill.app");
        fs::create_dir(&current)?;
        fs::write(current.join("version"), "old")?;
        let temp = tempfile::tempdir_in(dir.path())?;
        let candidate = temp.path().join(package_name());
        fs::create_dir(&candidate)?;
        fs::write(candidate.join("version"), "new")?;
        assert!(
            replace(&current, &candidate, |path| {
                assert_eq!(fs::read(path.join("version"))?, b"new");
                Err(invalid())
            })
            .is_err()
        );
        assert_eq!(fs::read(current.join("version"))?, b"old");
        replace(&current, &candidate, |_| Ok(()))?;
        assert_eq!(fs::read(current.join("version"))?, b"new");
        drop(temp);
        assert!(!candidate.exists());
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn only_the_expected_zip_root_is_extracted() -> io::Result<()> {
        use zip::write::SimpleFileOptions;
        for (name, ok) in [
            (format!("{}/{}", package_name(), EXECUTABLE), true),
            ("another-package/app".into(), false),
            (format!("{}/../other", package_name()), false),
        ] {
            let dir = tempfile::tempdir()?;
            let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )?;
            zip.write_all(b"example")?;
            assert_eq!(unpack(zip.finish()?, dir.path()).is_ok(), ok);
            assert!(!dir.path().join("other").exists());
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a locally built PWQ_TEST_MAC_ARCHIVE"]
    fn verify_local_mac_package_without_installing_it() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let archive =
            fs::File::open(std::env::var_os("PWQ_TEST_MAC_ARCHIVE").ok_or_else(invalid)?)?;
        unpack(archive, temp.path())?;
        let app = temp.path().join(package_name());
        let exe = app.join(EXECUTABLE);
        assert_eq!(installation(&exe)?, app);
        let original = fs::File::open(&exe)?;
        original.try_lock().map_err(io::Error::other)?;
        validate(&app, &app, env!("CARGO_PKG_VERSION"))?;
        assert!(validate(&app, &app, "123.123.123").is_err());
        assert!(Command::new(exe).arg("--version").status()?.success());
        Ok(())
    }
}
