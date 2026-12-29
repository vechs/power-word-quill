//! Replay a synthetic microphone via the production recording and transcript pipeline.
use super::*;

pub(super) fn start(window: &Window, cx: &Context<Desktop>) {
    let root = PathBuf::from(std::env::var_os("CALL_NOTES_PREVIEW_HOME").expect("preview root"));
    let helper = root.join("power-word-quill-media");
    assert_eq!(
        media::packaged_file("power-word-quill-media"),
        Some(helper.clone())
    );
    assert_eq!(
        std::fs::read(helper).expect("synthetic media helper"),
        include_bytes!("../../../../../tests/microphone/profile-input.py"),
        "Refusing to profile a real microphone"
    );
    let begin = Instant::now();
    cx.spawn_in(window, async move |weak, cx| {
        cx.update(|window, app| weak.update(app, |view, cx| view.request_permissions(window, cx)))
            .expect("window")
            .expect("permissions");
        let mut started = false;
        let mut stopped = None;
        let mut frames = 0;
        loop {
            assert!(
                begin.elapsed() < Duration::from_secs(120),
                "Recording timed out"
            );
            cx.background_executor()
                .timer(Duration::from_millis(33))
                .await;
            let done = weak
                .update(cx, |view, cx| {
                    assert!(
                        view.error.is_none(),
                        "Synthetic recording failed: {:?}",
                        view.error
                    );
                    if !started
                        && view.permissions.allows_microphone()
                        && view.feeds_idle()
                        && view.archive_load.is_none()
                        && view.library().is_some()
                    {
                        view.settings.model = root.join("model.bin");
                        view.settings.acceleration =
                            std::env::var("PWQ_PROFILE_WHISPER").expect("acceleration");
                        view.start_recording(true, cx);
                        assert!(view.live.is_some(), "Failed to start synthetic capture");
                        started = true;
                    } else if let Some(stop) = stopped {
                        if view.live.is_none() {
                            assert!(!view.timeline.rows.is_empty(), "Expected a transcript");
                            println!(
                                "PWQ_RECORDING {:.3} {:.3} {} {frames}",
                                begin.elapsed().as_secs_f64(),
                                Instant::now().duration_since(stop).as_secs_f64(),
                                view.timeline.rows.len()
                            );
                            return true;
                        }
                    } else if started && root.join("complete").is_file() {
                        stopped = Some(Instant::now());
                        view.stop_recording(cx);
                    }
                    false
                })
                .expect("desktop recording");
            cx.update(|window, app| {
                window.draw(app).clear(app);
                if done {
                    app.quit();
                }
            })
            .expect("recording window");
            frames += 1;
            if done {
                break;
            }
        }
    })
    .detach();
}
