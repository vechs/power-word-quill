//! Per-campaign counters cover overlapping transfers without leaking the request
//! path or user data to the UI. Cancellation and errors drop the same guard.
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(crate) struct Activity {
    downloads: AtomicUsize,
    uploads: AtomicUsize,
}

impl Activity {
    pub(crate) fn state(&self) -> (bool, bool) {
        (
            self.downloads.load(Ordering::Relaxed) > 0,
            self.uploads.load(Ordering::Relaxed) > 0,
        )
    }

    pub(super) fn download(&self) -> Transfer<'_> {
        Transfer::start(&self.downloads)
    }

    pub(super) fn upload(&self) -> Transfer<'_> {
        Transfer::start(&self.uploads)
    }
}

pub(super) struct Transfer<'a>(&'a AtomicUsize);
impl<'a> Transfer<'a> {
    fn start(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self(counter)
    }
}
impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_work_is_accounted_until_the_last_request_returns() {
        let activity = Activity::default();
        let first = activity.download();
        let other = activity.download();
        let up = activity.upload();
        assert_eq!(activity.state(), (true, true));
        drop(first);
        assert_eq!(activity.state(), (true, true));
        drop(other);
        assert_eq!(activity.state(), (false, true));
        drop(up);
        assert_eq!(activity.state(), (false, false));
    }
}
