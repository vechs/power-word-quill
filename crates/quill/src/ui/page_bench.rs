//! Measure the desktop's warm All Sessions view on disposable campaigns.

use super::*;
use store::pages::PAGE_SIZE;

#[test]
#[ignore = "run with scripts/benchmark-desktop.py"]
fn warm_timeline() -> StorageResult<()> {
    let folder = PathBuf::from(std::env::var_os("PWQ_BENCH_DIR").expect("synthetic campaign"));
    assert!(folder.join("synthetic-fixture").is_file());
    let sessions = std::env::var("PWQ_BENCH_SESSIONS")?.parse::<usize>()?;
    if std::env::var_os("PWQ_BENCH_PRIME").is_some() {
        let index = quill_core::storage::Index::open(&folder)?;
        assert_eq!(index.sessions()?.len(), sessions);
        return Ok(());
    }
    let library = Library { folder };
    let refs = ReferenceLibrary::default();
    let start = Instant::now();
    let mut first = 0.;
    let mut data = library.open_timeline(|_| first = start.elapsed().as_secs_f64() * 1000.)?;
    let mut timeline = Timeline::default();
    timeline.rebuild(Some(&data), &refs, None);
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    assert_eq!(timeline.rows.len(), sessions * 1000);
    assert_eq!(
        data.revisions.len(),
        sessions,
        "unexpected archive fallback"
    );
    let pages = data.pages.as_mut().expect("paged desktop");
    assert_eq!(pages.resident(), PAGE_SIZE);
    let mut jumps = Vec::new();
    for i in [1, 3, 5, 7, 9, 2, 4, 0] {
        let start = (i * (timeline.rows.len() / 10) / PAGE_SIZE) * PAGE_SIZE;
        let ids = timeline.rows[start..(start + PAGE_SIZE).min(timeline.rows.len())]
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>();
        let tick = Instant::now();
        let rows = library.read_page(&ids, &data.revisions)?;
        pages.insert(ids[0], rows);
        jumps.push(tick.elapsed().as_secs_f64() * 1000.);
        assert!(pages.cached(ids[0]).is_some());
        assert!(pages.resident() <= 5 * PAGE_SIZE);
    }
    jumps.sort_by(f64::total_cmp);
    let resident = pages.resident();
    println!("PWQ_PAGE {first:.3} {:.3}", (jumps[3] + jumps[4]) / 2.);
    println!("PWQ_DESKTOP {elapsed:.3} {resident}");
    Ok(())
}
