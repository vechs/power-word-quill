//! Synthetic directory lookup only. Run with rustc --edition 2024 -O.
#[path = "../../crates/quill_design/src/vtt/books.rs"]
mod vtt;
use std::{hint::black_box, time::Instant};
use vtt::{Books, Provider};

fn median_ns(mut run: impl FnMut()) -> u128 {
    run();
    let mut times = [0; 7];
    for t in &mut times {
        let start = Instant::now();
        run();
        *t = start.elapsed().as_nanos();
    }
    times.sort_unstable();
    times[3]
}

fn old_group(id: &str) -> &str {
    id.split_once(".JournalEntryPage.").unwrap().0
}

fn main() {
    assert!(
        Provider::Owlbear
            .book("JournalEntry.A.JournalEntryPage.B")
            .is_none()
    );
    let provider = Provider::Foundry;
    assert!(provider.offers_wizard("gm"));
    for size in [100, 1_000, 10_000] {
        let docs: Vec<_> = (0..size)
            .map(|i| format!("JournalEntry.b{}.JournalEntryPage.p{i}", i / 20))
            .collect();
        let mut lookup: Vec<_> = (0..size).collect();
        lookup.sort_unstable_by_key(|&i| &docs[i]);
        let build = || Books::index(provider, docs.iter().map(String::as_str).enumerate());
        let books = build();
        let setup = median_ns(|| {
            black_box(build());
        });
        let scan = median_ns(|| {
            for i in 0..500 {
                let id = black_box(&docs[(i * 37) % size]);
                let key = old_group(id);
                let siblings: Vec<_> = docs.iter().filter(|d| old_group(d) == key).collect();
                let position = siblings.iter().position(|d| *d == id).unwrap();
                assert_eq!(
                    black_box((position + 1, siblings.len())),
                    ((i * 37) % 20 + 1, 20)
                );
            }
        });
        let indexed = median_ns(|| {
            for i in 0..500 {
                let id = black_box(&docs[(i * 37) % size]);
                let pos = lookup.binary_search_by_key(&id, |&j| &docs[j]).unwrap();
                let page = books.page(lookup[pos]).unwrap();
                assert_eq!(
                    black_box((page.number, page.count)),
                    ((i * 37) % 20 + 1, 20)
                );
            }
        });
        println!(
            "{size} pages, build {setup} ns, 500 lookups scan {scan} ns, indexed {indexed} ns"
        );
    }
}
