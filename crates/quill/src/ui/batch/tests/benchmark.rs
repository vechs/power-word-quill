//! Isolate the work involved in revisiting a proposal during playback.
use super::*;
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "synthetic review latency probe, no audio device"]
fn review_latency() -> StorageResult<()> {
    let temp = tempfile::tempdir()?;
    let library = Library {
        folder: temp.path().join(".callnotes"),
    };
    let session = Uuid::new_v4();
    let mut feed = Feed::open(&library, session)?;
    let mut batch = Batch::default();
    for index in 0..1000 {
        let mut row = line(session, f64::from(index * 3));
        row.text = "A bright ship.".into();
        row.words = vec![
            timed("A", 0, 90),
            timed("bright", 90, 550),
            timed("ship.", 550, 950),
        ];
        feed.speech(&row, 0.)?;
        let proposal = Proposal::replacement(
            &row,
            "A white ship.".into(),
            vec![
                timed("A", 0, 90),
                timed("white", 90, 550),
                timed("ship.", 550, 950),
            ],
        );
        proposal.checkpoint(&library.folder, false)?;
        batch.proposals.push_back(proposal);
    }
    feed.publish_due(1.)?;
    drop(feed);
    assert_eq!(library.load_session_view(session)?.lines.len(), 1000);
    let start = Instant::now();
    let restored = restore(&library)?;
    let elapsed = start.elapsed();
    assert_eq!(restored.len(), 1000);
    println!(
        "PWQ_RESTORE count=1000 ms={:.3}",
        elapsed.as_secs_f64() * 1000.
    );
    for count in [1000, 876, 100, 1] {
        while batch.proposals.len() > count {
            batch.proposals.pop_front();
        }
        let mut timings = Vec::new();
        let mut ticks = Vec::new();
        let remote = [2u8; 640];
        for _ in 0..40 {
            let tick = Instant::now();
            for _ in 0..100 {
                let head = black_box(batch.proposals.front().expect("current draft"));
                black_box(head.playback_offset());
                let (id, gap) = head.key();
                black_box(batch.current_words(id, gap).expect("current words"));
                let mut mic = [1u8; 640];
                quill_core::recording::mix_block(black_box(&mut mic), black_box(&remote));
                black_box(mic);
            }
            ticks.push(tick.elapsed().as_secs_f64() * 1000. / 100.);
            let start = Instant::now();
            assert!(
                batch
                    .proposals
                    .front()
                    .expect("current draft")
                    .revalidate(&library)?
            );
            timings.push(start.elapsed().as_secs_f64() * 1000.);
        }
        timings.sort_by(f64::total_cmp);
        ticks.sort_by(f64::total_cmp);
        println!(
            "PWQ_REVIEW count={count} mix_p95_ms={:.4} check_p50_ms={:.3} check_p95_ms={:.3} over_20ms={}",
            ticks[37],
            timings[19],
            timings[37],
            timings.iter().filter(|&&value| value > 20.).count()
        );
    }
    Ok(())
}
