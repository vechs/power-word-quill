//! Resolve helper programs independently of recording and playback lifetimes.
use std::{path::PathBuf, process::Command};

pub fn packaged_file(relative: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|directory| directory.join(relative)))
        .filter(|path| path.is_file())
}

pub fn tool(name: &str) -> PathBuf {
    let executable = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let local =
        packaged_file(&executable).or_else(|| packaged_file(&format!("tools/{executable}")));
    #[cfg(target_os = "macos")]
    let local = local.or_else(|| {
        ["/opt/homebrew/bin", "/usr/local/bin"]
            .iter()
            .map(|path| std::path::Path::new(path).join(&executable))
            .find(|p| p.is_file())
    });
    local.unwrap_or_else(|| PathBuf::from(executable))
}

pub fn command(name: &str) -> Command {
    background(tool(name))
}

fn background(path: PathBuf) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(path);
        cmd.creation_flags(0x08000000);
        cmd
    }
    #[cfg(not(windows))]
    Command::new(path)
}

// The Windows helper is always this executable. Never silently fall back to
// looking up a similarly named executable on PATH after a discovery failure.
#[cfg(any(windows, test))]
fn windows_helper(executable: std::io::Result<PathBuf>) -> std::io::Result<Command> {
    let mut cmd = background(executable?);
    cmd.arg("--media");
    Ok(cmd)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn native_helper() -> std::io::Result<Command> {
    #[cfg(windows)]
    {
        windows_helper(std::env::current_exe())
    }
    #[cfg(target_os = "macos")]
    Ok(command("power-word-quill-media"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn missing_executable_stops_before_helper_launch() -> io::Result<()> {
        let denied = io::ErrorKind::PermissionDenied;
        assert_eq!(
            windows_helper(Err(denied.into()))
                .expect_err("unresolvable")
                .kind(),
            denied
        );
        let path = PathBuf::from("Synthetic Desktop.exe");
        let cmd = windows_helper(Ok(path.clone()))?;
        assert_eq!(cmd.get_program(), path.as_os_str());
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["--media"]);
        Ok(())
    }
}
