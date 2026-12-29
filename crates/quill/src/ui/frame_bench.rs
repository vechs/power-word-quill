//! Hidden GPUI window used only by scripts/benchmark-desktop.py --frames.
//! Excludes the platform compositor and display refresh.

use super::*;
mod review;
#[cfg(all(target_os = "macos", feature = "live-whisper"))]
mod whisper;

pub(crate) fn validate_fixture() -> Result<(), Box<dyn std::error::Error>> {
    let root =
        PathBuf::from(std::env::var_os("CALL_NOTES_PREVIEW_HOME").ok_or("Missing preview root")?);
    if !root.join("synthetic-fixture").is_file()
        || root.join("settings.json").exists()
        || !root
            .join("Transcripts/Synthetic/.callnotes/synthetic-fixture")
            .is_file()
    {
        return Err("Run scripts/benchmark-desktop.py --frames with a disposable campaign".into());
    }
    Ok(())
}

pub(super) fn start(window: &Window, cx: &Context<Desktop>) {
    #[cfg(all(target_os = "macos", feature = "live-whisper"))]
    if std::env::var_os("PWQ_PROFILE_WHISPER").is_some() {
        return whisper::start(window, cx);
    }
    if std::env::var_os("PWQ_REVIEW_FRAMES").is_some() {
        return review::start(window, cx);
    }
    if std::env::var_os("PWQ_UPDATE_HANDOFF_TEST").is_some() {
        return update_handoff(window, cx);
    }
    let begin = Instant::now();
    cx.spawn_in(window, async move |weak, cx| {
        let mut preview = None;
        let mut draws = Vec::with_capacity(61);
        let mut first_rows = None;
        let mut scanned = None;
        let mut longest = Duration::ZERO;
        loop {
            assert!(
                begin.elapsed() < Duration::from_secs(270),
                "GPUI frame benchmark timed out"
            );
            let poll = Instant::now();
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
            longest = longest.max(poll.elapsed());
            weak.update(cx, |view, cx| {
                assert!(view.error.is_none(), "Failed to open synthetic archive");
                if view.feeds_idle() && scanned.is_none() {
                    scanned = Some(begin.elapsed().as_secs_f64() * 1000.);
                }
                if first_rows.is_some() && draws.len() < 61 {
                    view.transcript_scroll.scroll_to(gpui::ListOffset {
                        item_ix: draws.len(),
                        offset_in_item: px(0.),
                    });
                    cx.notify();
                }
            })
            .expect("benchmark desktop");
            if draws.len() == 61 && scanned.is_none() {
                continue;
            }
            let tick = Instant::now();
            cx.update(|window, app| {
                window.refresh();
                window.draw(app).clear(app);
            })
            .expect("benchmark window");
            let elapsed = begin.elapsed().as_secs_f64() * 1000.;
            let draw = tick.elapsed().as_secs_f64() * 1000.;
            let (has_preview, count) = weak
                .read_with(cx, |view, _| {
                    (!view.archive_preview.is_empty(), view.timeline.rows.len())
                })
                .expect("benchmark rows");
            if has_preview && preview.is_none() {
                preview = Some(elapsed);
            }
            if let Some(first) = first_rows {
                if draws.len() < 61 {
                    draws.push(draw);
                }
                if draws.len() == 61
                    && let Some(feeds) = scanned
                {
                    draws.sort_by(f64::total_cmp);
                    println!(
                        "PWQ_FRAMES {:.3} {:.3} {:.3} {:.3} {feeds:.3} {:.3} {count}",
                        preview.unwrap_or(0.),
                        first,
                        draws[30],
                        draws[57],
                        longest.as_secs_f64() * 1000.
                    );
                    cx.update(|_, app| app.quit()).expect("close benchmark");
                    break;
                }
            } else if count > 0 {
                first_rows = Some(elapsed);
            }
        }
    })
    .detach();
}

// Exercise the real Settings save and quit path without contacting GitHub
// or touching an installation. Only the final approval pipe is simulated.
fn update_handoff(window: &Window, cx: &Context<Desktop>) {
    cx.spawn_in(window, async move |weak, cx| {
        let mut step = 0;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
            let done = weak
                .update(cx, |view, cx| {
                    if !view.feeds_idle() || view.archive_load.is_some() {
                        return false;
                    }
                    assert!(view.library().is_some() && view.error.is_none());
                    let open = |view: &mut Desktop, cx: &mut Context<Desktop>| {
                        view.open_settings(cx);
                        let Some(Dialog::Settings { root, .. }) = &view.dialog else {
                            panic!("Settings should be open");
                        };
                        root.entity_id()
                    };
                    let id = open(view, cx);
                    match step {
                        0 => {
                            view.save_settings(cx);
                            assert!(view.dialog.is_none() && !view.feeds_idle());
                        }
                        1 => {
                            let current = open(view, cx);
                            let unexpected = || panic!("Unexpected approval");
                            assert!(matches!(
                                view.finish_install(id, unexpected, cx),
                                Err(updates::Installation::Busy)
                            ));
                            view.publishing_feeds = true;
                            assert!(matches!(
                                view.finish_install(current, unexpected, cx),
                                Err(updates::Installation::Busy)
                            ));
                            view.publishing_feeds = false;
                            assert!(matches!(
                                view.finish_install(
                                    current,
                                    || Err(io::ErrorKind::BrokenPipe.into()),
                                    cx
                                ),
                                Err(updates::Installation::Failed)
                            ));
                            assert!(view.dialog.is_some());
                        }
                        _ => {
                            let mut approved = false;
                            assert!(
                                view.finish_install(
                                    id,
                                    || {
                                        approved = true;
                                        Ok(())
                                    },
                                    cx
                                )
                                .is_ok()
                            );
                            assert!(approved && view.feeds_idle() && view.dialog.is_some());
                            println!("PWQ_HANDOFF approved");
                            return true;
                        }
                    }
                    step += 1;
                    false
                })
                .expect("update test desktop");
            if done {
                break;
            }
        }
    })
    .detach();
}
