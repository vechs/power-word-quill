//! Paginated A4 transcripts. Type 3 glyphs are vector outlines with Unicode
//! maps, so readers can search and copy text without installing our fonts.
//! User strings never enter the PDF syntax directly.
use super::*;
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
    raw::TableProvider,
};
use std::fmt::Write as _;

const PLEX: &[u8] =
    include_bytes!("../../../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
const BANK: usize = 100; // Also the maximum mappings per beginbfchar block.
const WIDTH: f32 = 499.;

#[derive(Default)]
struct Outline {
    path: String,
    x: f32,
    y: f32,
}
impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        writeln!(self.path, "{x} {y} m").expect("String");
        (self.x, self.y) = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        writeln!(self.path, "{x} {y} l").expect("String");
        (self.x, self.y) = (x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.curve_to(
            (self.x + 2. * cx) / 3.,
            (self.y + 2. * cy) / 3.,
            (x + 2. * cx) / 3.,
            (y + 2. * cy) / 3.,
            x,
            y,
        );
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        writeln!(self.path, "{x1:.2} {y1:.2} {x2:.2} {y2:.2} {x} {y} c").expect("String");
        (self.x, self.y) = (x, y);
    }
    fn close(&mut self) {
        self.path.push_str("h\n");
    }
}

struct Glyph {
    width: u16,
    shape: String,
}

fn collect(face: &FontRef<'_>, missing: &mut BTreeSet<char>, found: &mut BTreeMap<char, Glyph>) {
    let size = Size::unscaled();
    let location = LocationRef::default();
    let units = face.metrics(size, location).units_per_em;
    if units == 0 {
        return;
    }
    let units = f32::from(units);
    let scale = 1000. / units;
    let cmap = face.charmap();
    let metrics = face.glyph_metrics(size, location);
    let outlines = face.outline_glyphs();
    missing.retain(|&ch| {
        let Some(id) = cmap.map(ch) else {
            return true;
        };
        let mut outline = Outline::default();
        if !ch.is_whitespace() {
            let Some(glyph) = outlines.get(id) else {
                return true;
            };
            if glyph
                .draw(DrawSettings::unhinted(size, location), &mut outline)
                .is_err()
                || outline.path.is_empty()
            {
                return true;
            }
        }
        let width = (metrics.advance_width(id).unwrap_or(units) * scale).round() as u16;
        let shape = format!(
            "{width} 0 d0\n{scale:.6} 0 0 {scale:.6} 0 0 cm\n{}f",
            outline.path
        );
        found.insert(ch, Glyph { width, shape });
        false
    });
}

#[derive(Default)]
struct Document {
    objects: Vec<String>,
}

impl Document {
    fn add(&mut self, object: String) -> usize {
        self.objects.push(object);
        self.objects.len()
    }

    fn stream(&mut self, body: &str) -> usize {
        self.add(format!(
            "<< /Length {} >>\nstream\n{body}\nendstream",
            body.len()
        ))
    }

    fn finish(mut self, out: &mut impl Write, pages: &[usize]) -> io::Result<()> {
        let kids = pages
            .iter()
            .map(|id| format!("{id} 0 R "))
            .collect::<String>();
        self.objects[0] = format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len());
        let root = self.add("<< /Type /Catalog /Pages 1 0 R >>".into());
        let header = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n";
        out.write_all(header)?;
        let mut position = header.len();
        let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", self.objects.len() + 1);
        for (i, object) in self.objects.iter().enumerate() {
            writeln!(table, "{position:010} 00000 n ").expect("String");
            let entry = format!("{} 0 obj\n{object}\nendobj\n", i + 1);
            out.write_all(entry.as_bytes())?;
            position += entry.len();
        }
        writeln!(
            out,
            "{table}trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{position}\n%%EOF",
            self.objects.len() + 1
        )
    }
}

struct Font {
    codes: BTreeMap<char, (usize, u16)>,
    resource: usize,
}

// OS/2 fsType. Only embed subsets of installable, preview/print or editable
// fonts. Reject restricted, no-subsetting, bitmap-only and unknown flags.
fn allows_embedding(fs_type: u16) -> bool {
    matches!(fs_type, 0 | 0x04 | 0x08)
}

fn fonts(doc: &mut Document, mut missing: BTreeSet<char>) -> Font {
    let mut glyphs = BTreeMap::new();
    collect(
        &FontRef::new(PLEX).expect("bundled Plex"),
        &mut missing,
        &mut glyphs,
    );
    if !missing.is_empty() {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        for item in fonts
            .faces()
            .filter(|f| f.style == fontdb::Style::Normal && f.weight == fontdb::Weight::NORMAL)
        {
            fonts.with_face_data(item.id, |bytes, index| {
                if let Ok(face) = FontRef::from_index(bytes, index)
                    && face.os2().is_ok_and(|os2| allows_embedding(os2.fs_type()))
                {
                    collect(&face, &mut missing, &mut glyphs);
                }
            });
            if missing.is_empty() {
                break;
            }
        }
    }
    // Preserve Unicode extraction even if a glyph is unavailable locally.
    for ch in missing {
        glyphs.insert(
            ch,
            Glyph {
                width: 700,
                shape: "700 0 d0 40 0 600 700 re 80 40 520 620 re f*".into(),
            },
        );
    }
    let mut resources = String::from("<< /Font << ");
    let mut codes = BTreeMap::new();
    for (bank, chunk) in glyphs
        .into_iter()
        .collect::<Vec<_>>()
        .chunks(BANK)
        .enumerate()
    {
        let (mut widths, mut names, mut glyph_refs) = (String::new(), String::new(), String::new());
        let mut map = format!(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Quill{bank} def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n{} beginbfchar\n",
            chunk.len()
        );
        for (code, (ch, glyph)) in chunk.iter().enumerate() {
            codes.insert(*ch, (bank * BANK + code, glyph.width));
            write!(widths, "{} ", glyph.width).expect("String");
            write!(names, "/g{code} ").expect("String");
            write!(glyph_refs, "/g{code} {} 0 R ", doc.stream(&glyph.shape)).expect("String");
            write!(map, "<{code:02X}> <").expect("String");
            for unit in ch.encode_utf16(&mut [0; 2]) {
                write!(map, "{unit:04X}").expect("String");
            }
            map.push_str(">\n");
        }
        map.push_str("endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend");
        let unicode = doc.stream(&map);
        let font=doc.add(format!("<< /Type /Font /Subtype /Type3 /FontBBox [-1000 -500 2500 2000] /FontMatrix [0.001 0 0 0.001 0 0] /Encoding << /Type /Encoding /Differences [0 {names}] >> /FirstChar 0 /LastChar {} /Widths [{widths}] /CharProcs << {glyph_refs} >> /Resources << >> /ToUnicode {unicode} 0 R >>",chunk.len()-1));
        write!(resources, "/F{bank} {font} 0 R ").expect("String");
    }
    resources.push_str(">> >>");
    Font {
        codes,
        resource: doc.add(resources),
    }
}

struct Layout<'a> {
    document: &'a mut Document,
    font: &'a Font,
    pages: Vec<usize>,
    stream: String,
    y: f32,
}

impl Layout<'_> {
    fn finish_page(&mut self) {
        let content = self.document.stream(&self.stream);
        self.pages.push(self.document.add(format!("<< /Type /Page /Parent 1 0 R /MediaBox [0 0 595 842] /Resources {} 0 R /Contents {content} 0 R >>",self.font.resource)));
        self.stream.clear();
        self.y = 800.;
    }

    fn line(&mut self, text: &str, size: u8, colour: &str) {
        self.y -= size as f32 * 1.38;
        if self.y < 46. {
            self.finish_page();
            self.y -= size as f32 * 1.38;
        }
        write!(self.stream, "BT {colour} rg 48 {:.1} Td ", self.y).expect("String");
        let mut bank = None;
        for ch in text.chars() {
            let (id, _) = self.font.codes[&ch];
            if bank != Some(id / BANK) {
                if bank.is_some() {
                    self.stream.push_str("> Tj ");
                }
                bank = Some(id / BANK);
                write!(self.stream, "/F{} {size} Tf <", id / BANK).expect("String");
            }
            write!(self.stream, "{:02X}", id % BANK).expect("String");
        }
        if bank.is_some() {
            self.stream.push_str("> Tj ");
        }
        self.stream.push_str("ET\n");
    }

    fn paragraph(&mut self, text: &str, size: u8, colour: &str) {
        let codes = &self.font.codes;
        let width = |ch: char| codes[&ch].1 as f32 * size as f32 / 1000.;
        for paragraph in text.lines() {
            let mut line = String::new();
            let mut used = 0.;
            for word in paragraph.split_whitespace() {
                let advance = word.chars().map(width).sum::<f32>();
                if !line.is_empty() {
                    if used + width(' ') + advance > WIDTH {
                        self.line(&line, size, colour);
                        line.clear();
                        used = 0.;
                    } else {
                        line.push(' ');
                        used += width(' ');
                    }
                }
                for ch in word.chars() {
                    if used + width(ch) > WIDTH {
                        self.line(&line, size, colour);
                        line.clear();
                        used = 0.;
                    }
                    used += width(ch);
                    line.push(ch);
                }
            }
            self.line(&line, size, colour);
        }
    }
}

pub(super) fn write(out: &mut impl Write, title: &str, rows: &[Row]) -> io::Result<()> {
    let mut chars = title
        .chars()
        .chain("() ·0123456789:".chars())
        .collect::<BTreeSet<_>>();
    for row in rows {
        chars.extend(
            row.session
                .chars()
                .chain(row.line.speaker.chars())
                .chain(row.line.actor.as_deref().unwrap_or_default().chars())
                .chain(row.line.text.chars()),
        );
    }
    render(out, chars, |layout| {
        let ink = "0.16 0.10 0.15";
        let accent = "0.43 0.28 0.02";
        layout.paragraph(title, 22, ink);
        let mut previous = None;
        for row in rows {
            if previous != Some(row.line.session) {
                if layout.y < 130. {
                    layout.finish_page();
                }
                layout.y -= 10.;
                layout.paragraph(row.session, 15, accent);
                previous = Some(row.line.session);
            }
            if layout.y < 92. {
                layout.finish_page();
            }
            layout.y -= 9.;
            layout.paragraph(
                &format!("{} · {}", clock(row.line.time), row.speaker()),
                10,
                accent,
            );
            layout.paragraph(&row.line.text, 11, ink);
        }
    })
}

// Build the font subset exclusively from reviewed text. Even unused glyphs
// from the original would otherwise be present in the Unicode map.
pub(super) fn reviewed(out: &mut impl Write, text: &str) -> io::Result<()> {
    render(out, text.chars().chain([' ']).collect(), |layout| {
        layout.paragraph(text, 11, "0.16 0.10 0.15");
    })
}

fn render(
    out: &mut impl Write,
    mut chars: BTreeSet<char>,
    draw: impl FnOnce(&mut Layout<'_>),
) -> io::Result<()> {
    chars.retain(|ch| !ch.is_whitespace() || *ch == ' ');
    let mut doc = Document::default();
    doc.add(String::new()); // Forward reference from every page to its parent.
    let font = fonts(&mut doc, chars);
    let mut layout = Layout {
        document: &mut doc,
        font: &font,
        pages: Vec::new(),
        stream: String::new(),
        y: 800.,
    };
    draw(&mut layout);
    layout.finish_page();
    let pages = layout.pages;
    doc.finish(out, &pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_subsets_only_permitted_outlines() {
        for flags in [0, 4, 8] {
            assert!(allows_embedding(flags));
            for denied in [2, 0x100, 0x200] {
                assert!(!allows_embedding(flags | denied));
            }
        }
    }

    #[test]
    fn plex_outlines_have_advances_and_leave_missing_glyphs_for_fallback() {
        let mut missing = BTreeSet::from(['Q', ' ', 'é', char::MAX]);
        let mut found = BTreeMap::new();
        collect(
            &FontRef::new(PLEX).expect("bundled Plex"),
            &mut missing,
            &mut found,
        );
        assert_eq!(missing, BTreeSet::from([char::MAX]));
        assert!(found[&'Q'].shape.contains(" m\n"));
        assert!(found[&'é'].shape.contains(" c\n"));
        assert!(!found[&' '].shape.contains(" m\n"));
        assert!(found[&'Q'].width > found[&' '].width && found[&' '].width > 0);
    }
}
