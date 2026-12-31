//! Generate the styles visible before WASM starts, including native login and
//! the navigation shared by GPUI and the hybrid host. No runtime network I/O.
#![allow(
    unused_crate_dependencies,
    reason = "The CSS generator uses design tokens and inherits the library's serialisation dependencies"
)]
use quill_design::{journal, metrics, studio_palette};
fn theme(index: usize) {
    let palette = studio_palette(index);
    println!("{}", palette.css_variables());
    for i in 0..journal::COLLECTIONS.len() {
        let ink = journal::collection_ink(i, palette.panel, palette.text);
        println!("--pwq-collection-{i}:#{ink:06x};");
    }
    println!("}}");
}

fn main() {
    use quill_design::navigation::KnowledgeHeader as Header;
    println!(":root {{");
    for (name, value) in [
        ("control", metrics::CONTROL),
        ("touch", metrics::TOUCH),
        ("swatch", quill_design::transcript::SWATCH_SIZE),
        ("icon", metrics::ICON),
        ("body", metrics::BODY),
        ("caption", metrics::CAPTION),
        ("title", metrics::TITLE),
        ("gap", metrics::GAP),
        ("radius", metrics::RADIUS),
        ("board-min", quill_design::board::MIN_WIDTH),
        ("search-width", Header::FIELD),
        ("search-height", Header::HEIGHT),
        ("graph-min", metrics::GRAPH_MIN_WIDTH),
        (
            "session-tools",
            quill_design::navigation::SessionTool::WIDTH,
        ),
        ("notebook-index", quill_design::composer::INDEX_WIDTH),
        ("journal-index", journal::INDEX_WIDTH),
        ("journal-compact", journal::COMPACT_WIDTH),
        ("journal-aside", journal::ASIDE_WIDTH),
        ("journal-article", journal::ARTICLE_WIDTH),
        ("journal-title", journal::TITLE_SIZE),
        ("journal-row", journal::ROW_HEIGHT),
    ] {
        println!("--pwq-{name}:{value}px;");
    }
    // Brand colours and elevation are independent of the campaign theme.
    for (name, ink) in [
        ("popover-shadow", "00000033"),
        ("panel-shadow", "00000044"),
        ("sheet-backdrop", "00000080"),
        ("menu-backdrop", "00000075"),
        ("provider-light", "ffffff"),
        ("google-ink", "30343b"),
        ("google-border", "d0d4db"),
        ("discord-surface", "515de0"),
        ("facebook-surface", "1467d8"),
    ] {
        println!("--pwq-{name}:#{ink};");
    }
    theme(0);
    for (index, name) in [(1, "light"), (2, "contrast")] {
        println!("[data-theme={name}] {{");
        theme(index);
    }
    println!(
        "@media (width < {}px) {{ [data-knowledge-nav] {{ --tab-caption:0px; }} }}",
        Header::COMPACT
    );
    println!(
        "@media (width < {}px) {{ [data-knowledge-nav] {{ --header-title:none; --create-caption:0px; --pwq-search-width:{}px; }} }}",
        Header::NARROW,
        Header::SHORT_FIELD
    );
    // Container query thresholds cannot reference custom properties.
    println!(
        "@container journal (width < {}px) {{ .journal-layout {{ --journal-columns:var(--pwq-journal-compact) minmax(0,1fr); }} .journal-inspector {{ grid-column: 2; }} .journal-collections {{ grid-row: 1 / 3; }} }}",
        journal::INLINE_ASIDE
    );
}
