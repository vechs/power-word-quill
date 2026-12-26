use std::path::Path;

#[cfg(unix)]
fn available(path: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(path).ok()?;
    let size = if stat.f_frsize == 0 {
        stat.f_bsize
    } else {
        stat.f_frsize
    };
    stat.f_bavail.checked_mul(size)
}

#[cfg(windows)]
fn available(path: &Path) -> Option<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let mut bytes = 0;
    // SAFETY: the path lives through this synchronous call and bytes is a writable u64.
    #[expect(unsafe_code)]
    unsafe {
        GetDiskFreeSpaceExW(
            &HSTRING::from(path.as_os_str()),
            Some(&mut bytes),
            None,
            None,
        )
    }
    .ok()?;
    Some(bytes)
}

pub(super) fn preflight(path: &Path, deferred: bool) -> Option<(u64, u64, u64)> {
    let bytes = available(path)?;
    Some((
        bytes,
        minutes(bytes, 0., false, false, deferred, 0),
        minutes(bytes, 0., true, false, deferred, 0),
    ))
}

fn minutes(
    bytes: u64,
    seconds: f64,
    solo: bool,
    spatial: bool,
    deferred: bool,
    speakers: usize,
) -> u64 {
    let rate = 32_000 * (if solo { 1 } else { 2 } + speakers as u64);
    // Current segments already occupy disk. Budget the final copy of those
    // samples, two copies of future samples and some room for metadata.
    // Deferred also spools gated f32 audio (twice the WAV byte rate).
    bytes
        .saturating_sub((seconds * rate as f64).ceil() as u64)
        .saturating_sub(64 << 20)
        / ((rate * if deferred { 4 } else { 2 } + if spatial { 128_800 } else { 0 }) * 60)
}

pub(super) fn remaining(
    path: &Path,
    seconds: f64,
    solo: bool,
    spatial: bool,
    deferred: bool,
    speakers: usize,
) -> Option<u64> {
    Some(minutes(
        available(path)?,
        seconds,
        solo,
        spatial,
        deferred,
        speakers,
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reserves_space_for_finalizing_existing_and_future_audio() {
        let free = (64 << 20) + 64_000 * 3600;
        assert_eq!(super::minutes(free, 0., false, false, false, 0), 30);
        assert_eq!(super::minutes(free, 0., false, false, false, 4), 10);
        assert_eq!(super::minutes(free, 0., false, false, true, 0), 15);
        assert_eq!(super::minutes(free, 0., true, false, false, 0), 60);
        assert_eq!(super::minutes(free, 1800., false, false, false, 0), 15);
        assert_eq!(super::minutes(10, 43200., false, false, false, 0), 0);
    }
}
