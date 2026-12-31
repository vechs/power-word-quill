//! Keep the isolated operator binary independent of the portal and design crate.
//! PWQ_WRITE_OPERATOR_ICONS=1 cargo test -p quill_design --test operator_icons
use quill_design::{Glyph, icons};
use std::{fmt::Write, fs, path::Path};

#[test]
fn operator_icons_match_the_shared_catalogue() -> Result<(), Box<dyn std::error::Error>> {
    const BEGIN: &str = "<!-- Begin generated operator icons -->\n";
    const END: &str = "<!-- End generated operator icons -->";
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../quill_server/src/operator/index.html");
    let html = fs::read_to_string(&file)?;
    let (head, rest) = html
        .split_once(BEGIN)
        .ok_or("Missing operator icon start")?;
    let (actual, tail) = rest.split_once(END).ok_or("Missing operator icon end")?;
    let mut expected = String::new();
    let catalogue = icons();
    for glyph in [
        Glyph::Lock,
        Glyph::Refresh,
        Glyph::Check,
        Glyph::Flag,
        Glyph::Export,
    ] {
        let path = glyph.path();
        let id = path.trim_end_matches(".svg");
        let svg = std::str::from_utf8(catalogue[path])?;
        writeln!(expected, r#"<template id="glyph-{id}">{svg}</template>"#)?;
    }
    if std::env::var("PWQ_WRITE_OPERATOR_ICONS").as_deref() == Ok("1") {
        fs::write(file, format!("{head}{BEGIN}{expected}{END}{tail}"))?;
    } else {
        assert_eq!(actual, expected, "Regenerate the operator glyphs");
    }
    Ok(())
}
