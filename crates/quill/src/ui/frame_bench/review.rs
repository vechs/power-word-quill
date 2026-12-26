//! Combine real rendered review cards, source rechecks and playback pacing.
use super::*;

pub(super) fn start(window: &Window, cx: &Context<Desktop>) {
    cx.spawn_in(window, async move |weak, cx| {
        let begin = Instant::now();
        loop {
            assert!(
                begin.elapsed() < Duration::from_secs(90),
                "fixture did not load"
            );
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
            let ready = weak
                .read_with(cx, |view, _| {
                    assert!(view.error.is_none(), "synthetic review archive unavailable");
                    view.feeds_idle() && view.timeline.rows.len() == 1000
                })
                .expect("benchmark desktop");
            if ready {
                break;
            }
            cx.update(|window, app| window.draw(app).clear(app))
                .expect("initial draw");
        }
        let session = Uuid::from_u128(10_000_000);
        let library = weak
            .read_with(cx, |v, _| v.library())
            .expect("view")
            .expect("library");
        let data = library
            .load_session_view(session)
            .expect("synthetic session");
        assert_eq!(data.lines.len(), 1000);
        for count in [0, 1000, 876, 100] {
            let mixer = weak
                .update(cx, |view, cx| {
                    view.batch.bench_fill(&data.lines[..count]);
                    view.playback = Some(Playback {
                        wave: Default::default(),
                        speakers: Default::default(),
                        separated: true,
                        session,
                        path: library.folder.join("synthetic.pcm"),
                        duration: 10000.,
                        position: 0.,
                        started: Some((Instant::now(), media::Speed::default())),
                    });
                    cx.notify();
                    Arc::clone(&view.mixer)
                })
                .expect("review fixture");
            cx.update(|window, app| window.draw(app).clear(app))
                .expect("warm review");
            let output = std::thread::spawn(move || media::review_bench::run(&mixer));
            let mut draws = Vec::new();
            let mut checks = Vec::new();
            let mut i = 0usize;
            while !output.is_finished() {
                let frame = Instant::now();
                weak.update(cx, |view, cx| {
                    if count > 0 && i.is_multiple_of(5) {
                        let t = Instant::now();
                        view.batch.bench_next(&library);
                        checks.push(t.elapsed());
                    }
                    view.transcript_scroll.scroll_to(gpui::ListOffset {
                        item_ix: i % 60,
                        offset_in_item: px(0.),
                    });
                    cx.notify();
                })
                .expect("proposal");
                cx.update(|window, app| {
                    window.refresh();
                    window.draw(app).clear(app);
                })
                .expect("draw review");
                draws.push(frame.elapsed());
                i += 1;
                cx.background_executor()
                    .timer(
                        Duration::from_millis(16)
                            .saturating_sub(frame.elapsed())
                            .max(Duration::from_millis(1)),
                    )
                    .await;
            }
            let sample = output.join().expect("mixer thread").expect("PCM output");
            assert!(!draws.is_empty() && (count == 0 || !checks.is_empty()));
            report(count, &mut draws, &mut checks, &sample);
        }
        cx.update(|_, app| app.quit())
            .expect("close review benchmark");
    })
    .detach();
}

fn p95(values: &mut [Duration]) -> f64 {
    values.sort_unstable();
    values
        .get((values.len() * 95).div_ceil(100).saturating_sub(1))
        .map_or(0., |t| t.as_secs_f64() * 1000.)
}

fn report(
    count: usize,
    draws: &mut [Duration],
    checks: &mut [Duration],
    sample: &media::review_bench::Sample,
) {
    println!(
        "PWQ_REVIEW_FRAMES count={count} frames={} update_draw_p95_ms={:.2} checks={} \
         check_p95_ms={:.2} mixer_max_gap_ms={:.2} late_blocks={}/150",
        draws.len(),
        p95(draws),
        checks.len(),
        p95(checks),
        sample.longest_gap.as_secs_f64() * 1000.,
        sample.misses
    );
}
