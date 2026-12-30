//! Render the connector's inert description vocabulary using native text runs.
//! No HTML, scripts, images, CSS or embedded Foundry actions are interpreted.
use super::*;
use gpui::{FontStyle, FontWeight, HighlightStyle, InteractiveText, PromptButton, StyledText};
use std::ops::Range;
use url::Url;

#[derive(Deserialize)]
pub(super) struct Detail {
    label: String,
    value: String,
}

/// Only the identified item projection includes typed fields. A name,
/// parent label or legacy fallback body alone is insufficient.
pub(super) fn item_fields(details: &[Detail]) -> Option<(String, Option<u32>)> {
    let mut kind = None;
    let mut quantity = None;
    for field in details {
        match field.label.as_str() {
            "Type" => {
                if kind.is_some()
                    || field.value.trim().is_empty()
                    || field.value.contains(char::is_control)
                {
                    return None;
                }
                kind = Some(field.value.clone());
            }
            "Quantity" => {
                if quantity.is_some() {
                    return None;
                }
                quantity = Some(field.value.parse().ok()?);
            }
            _ => {}
        }
    }
    Some((kind?, quantity))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum BlockKind {
    Paragraph,
    Heading,
    Bullet,
    Number,
    Quote,
    Rule,
    Table,
}

#[derive(Deserialize)]
pub(super) struct Block {
    kind: BlockKind,
    #[serde(default)]
    level: u8,
    #[serde(default)]
    number: u32,
    #[serde(default)]
    runs: Vec<Run>,
    #[serde(default)]
    rows: Vec<Vec<TableCell>>,
    #[serde(skip)]
    table: Option<(usize, gpui::ScrollHandle)>,
}

#[derive(Deserialize)]
struct TableCell {
    #[serde(default)]
    header: bool,
    runs: Vec<Run>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Run {
    text: String,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    link: bool,
    href: Option<String>,
    uuid: Option<String>,
}

// Virtualise the page down to individual table rows. The first and last
// list items contain the document title/import controls and related links.
pub(super) struct Reader {
    pub(super) scroll: gpui::ListState,
    rows: Vec<(usize, usize)>,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            scroll: gpui::ListState::new(2, gpui::ListAlignment::Top, px(140.)),
            rows: Vec::new(),
        }
    }
}

pub(super) fn affected(page: &Page, changed: &BTreeSet<String>) -> bool {
    changed.contains(&page.doc.uuid)
        || page.doc.links.iter().any(|id| changed.contains(id))
        || page.blocks.iter().any(|block| {
            block
                .runs
                .iter()
                .chain(block.rows.iter().flatten().flat_map(|cell| &cell.runs))
                .any(|run| run.uuid.as_ref().is_some_and(|id| changed.contains(id)))
        })
}

fn external_url(raw: &str) -> Option<String> {
    if raw.len() > 2048
        || !raw.starts_with("https://")
        || raw.contains(['\\', '?', '<', '>'])
        || raw.contains(char::is_whitespace)
        || raw.contains(char::is_control)
        || raw
            .as_bytes()
            .split(|c| !c.is_ascii_hexdigit())
            .any(|part| part.len() >= 64)
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let host = url.domain()?;
    let (_, suffix) = host.rsplit_once('.')?;
    if !url.username().is_empty()
        || url.password().is_some()
        || host
            .split('.')
            .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        || suffix.len() < 2
        || !suffix.bytes().all(|b| b.is_ascii_alphabetic())
        || matches!(suffix, "localhost" | "local" | "internal" | "lan")
        || url.as_str().len() > 2048
    {
        return None;
    }
    Some(url.into())
}

fn readable(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

fn prepare_runs(runs: &mut [Run], catalog: &Catalog, budget: &mut usize) -> bool {
    if runs.len() > 1024 || runs.len() > *budget {
        return false;
    }
    *budget -= runs.len();
    for run in runs {
        if !readable(&run.text) {
            return false;
        }
        if catalog.offline && (run.uuid.is_some() || run.href.is_some() || run.link) {
            return false;
        }
        // Preserve the label even if a target isn't part of this user's
        // catalogue. Never guess targets by document name.
        match (run.uuid.take(), run.href.take()) {
            (Some(id), None) if catalog.get(&id).is_some() => run.uuid = Some(id),
            (None, Some(raw)) => {
                run.href = external_url(&raw);
                run.link |= run.href.is_none();
            }
            (None, None) => {}
            _ => run.link = true,
        }
    }
    true
}

/// Validate and index a newly authorised page once, before it is displayed.
pub(super) fn validate(page: &mut Page, catalog: &Catalog) -> bool {
    if !page.levels.is_empty() || page.level.is_some() {
        let mut ids = BTreeSet::new();
        if !catalog.gm
            || catalog.offline
            || page.doc.kind != Kind::Scene
            || !page.doc.uuid.starts_with("Scene.")
            || page.levels.len() > 64
            || page.levels.iter().any(|level| {
                level.id.is_empty()
                    || level.id.len() > 64
                    || !level
                        .id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    || !ids.insert(level.id.as_str())
                    || !readable(&level.name)
                    || level.name.contains(char::is_control)
                    || level.name.trim().is_empty()
                    || level.name.chars().count() > 160
            })
            || !page.level.as_deref().is_some_and(|id| ids.contains(id))
        {
            return false;
        }
    }
    if let Some(png) = page.map.take() {
        let journal = page.doc.tab() == Kind::Journal
            && quill_design::vtt::Provider::Foundry
                .book(&page.doc.uuid)
                .is_some();
        if !catalog.gm || catalog.offline || !(page.doc.kind == Kind::Scene || journal) {
            return false;
        }
        // Reuse the Notebook decoder. It rejects animation, limits the
        // decoded size, and strips metadata before any preview or copy.
        if let Some(image) = super::super::library::decode_image(&png) {
            let size =
                |i: usize| u32::from_be_bytes(std::array::from_fn(|j| image.bytes[i + j])) as f32;
            let aspect = size(16) / size(20);
            page.image = Some((image, aspect));
        }
    }
    if !page.pages.is_empty()
        && (catalog.offline
            || page.doc.tab() != Kind::Packs
            || page.doc.kind != Kind::Journal
            || page.pages[0] != 0
            || page.pages.len() > page.blocks.len()
            || page.pages.windows(2).any(|pair| pair[0] >= pair[1])
            || page.pages.iter().any(|&i| {
                !page
                    .blocks
                    .get(i)
                    .is_some_and(|b| matches!(b.kind, BlockKind::Heading))
            }))
    {
        return false;
    }
    let actor = page.doc.kind == Kind::Actor
        && !catalog.offline
        && (catalog.gm || page.doc.access == Access::Owner);
    if page.details.len() > 24
        || (!page.details.is_empty() && page.doc.kind != Kind::Item && !actor)
        || !page.details.iter().all(|d| {
            readable(&d.label)
                && d.label.chars().count() <= 80
                && readable(&d.value)
                && d.value.chars().count() <= 320
        })
        || page.blocks.len() > 2048
        || (!page.blocks.is_empty() && !matches!(page.doc.kind, Kind::Item | Kind::Journal))
    {
        return false;
    }
    let mut budget = 16384;
    let mut rows = Vec::new();
    for (index, block) in page.blocks.iter_mut().enumerate() {
        if block.level > 6 || block.number > 100_000 {
            return false;
        }
        match block.kind {
            BlockKind::Table => {
                if !block.runs.is_empty() || block.rows.is_empty() || block.rows.len() > 256 {
                    return false;
                }
                let mut width = 0;
                for (n, row) in block.rows.iter_mut().enumerate() {
                    if row.is_empty()
                        || row.len() > 24
                        || !row
                            .iter_mut()
                            .all(|cell| prepare_runs(&mut cell.runs, catalog, &mut budget))
                    {
                        return false;
                    }
                    width = width.max(row.len());
                    rows.push((index, n));
                }
                block.table = Some((width, gpui::ScrollHandle::new()));
            }
            _ => {
                if !block.rows.is_empty() || !prepare_runs(&mut block.runs, catalog, &mut budget) {
                    return false;
                }
                rows.push((index, 0));
            }
        }
    }
    // Convert pack page boundaries from block indexes to virtual rows,
    // including table expansion and the document title at row zero.
    for index in &mut page.pages {
        *index = rows.partition_point(|&(block, _)| block < *index) + 1;
    }
    page.reader.scroll.reset(rows.len() + 2);
    page.reader.rows = rows;
    true
}

fn confirm_external(url: &str, window: &mut Window, cx: &mut gpui::App) {
    let answer = window.prompt(
        gpui::PromptLevel::Warning,
        tr("Open external link?"),
        Some(url),
        &[
            PromptButton::cancel(tr("Cancel")),
            PromptButton::new(tr("Open in Browser")),
        ],
        cx,
    );
    let url = url.to_owned();
    cx.spawn(async move |cx| {
        if matches!(answer.await, Ok(1)) {
            cx.update(|cx| cx.open_url(&url));
        }
    })
    .detach();
}

enum Destination {
    Document(String),
    Website(String),
}

impl Run {
    fn style(&self) -> HighlightStyle {
        let active = self.uuid.is_some() || self.href.is_some();
        HighlightStyle {
            color: active.then(|| color(ACCENT).into()),
            font_style: self.italic.then_some(FontStyle::Italic),
            font_weight: if self.bold {
                Some(FontWeight::BOLD)
            } else if self.link || active {
                Some(FontWeight::SEMIBOLD)
            } else {
                None
            },
            background_color: (self.code || self.link && !active).then(|| color(SELECTED).into()),
            underline: (self.underline || active).then_some(gpui::UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            strikethrough: self.strike.then_some(gpui::StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
}

// GPUI's highlight and click ranges are UTF-8 byte offsets, including for
// labels composed of several overlapping emphasis styles.
#[derive(Default)]
struct Inline {
    text: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, Destination)>,
}

impl Inline {
    fn from_runs(runs: &[Run]) -> Self {
        let mut line = Self::default();
        for run in runs.iter().filter(|r| !r.text.is_empty()) {
            let start = line.text.len();
            line.text.push_str(&run.text);
            let bytes = start..line.text.len();
            line.styles.push((bytes.clone(), run.style()));
            if let Some(id) = &run.uuid {
                line.links.push((bytes, Destination::Document(id.clone())));
            } else if let Some(url) = &run.href {
                line.links.push((bytes, Destination::Website(url.clone())));
            }
        }
        line
    }

    fn render(self, cx: &Context<Desktop>) -> AnyElement {
        let text = StyledText::new(self.text).with_highlights(self.styles);
        if self.links.is_empty() {
            return text.into_any_element();
        }
        let links = Rc::new(self.links);
        let tips = Rc::clone(&links);
        let view = cx.weak_entity();
        InteractiveText::new("foundry-inline", text)
            .tooltip(move |at, _, cx| {
                let (_, target) = tips.iter().find(|(range, _)| range.contains(&at))?;
                let hint = match target {
                    Destination::Document(id) => {
                        let view = view.upgrade()?;
                        view.read(cx).world.catalog.as_ref()?.get(id)?.name.clone()
                    }
                    Destination::Website(url) => url.clone(),
                };
                Some(cx.new(|_| ReferenceTooltip(hint)).into())
            })
            .on_click(
                links.iter().map(|(range, _)| range.clone()).collect(),
                cx.processor(move |view, n: usize, window, cx| match &links[n].1 {
                    Destination::Document(id) => {
                        view.world.open(id, true, cx);
                        cx.notify();
                    }
                    Destination::Website(url) => confirm_external(url, window, cx),
                }),
            )
            .into_any_element()
    }
}

fn table_row(block: &Block, n: usize, cx: &Context<Desktop>) -> AnyElement {
    let Some((columns, scroll)) = &block.table else {
        return div().into_any_element();
    };
    // A shared horizontal offset keeps offscreen columns aligned across
    // virtualised rows. Shorter rows retain blank cells in the same grid.
    let mut row = div().flex().w_full().min_w(px(112. * *columns as f32));
    for i in 0..*columns {
        let cell = block.rows[n].get(i);
        let header = cell.is_some_and(|c| c.header);
        row = row.child(
            div()
                .id(("cell", i))
                .role(if header {
                    Role::ColumnHeader
                } else {
                    Role::Cell
                })
                .flex_1()
                .min_w_0()
                .px_3()
                .py_2()
                .border_b_1()
                .border_r_1()
                .when(i == 0, |d| d.border_l_1())
                .when(n == 0, |d| d.border_t_1())
                .border_color(color(BORDER))
                .when(n % 2 == 1, |d| d.bg(color(SIDEBAR)))
                .when(header, |d| d.bg(color(PANEL)).font_weight(FontWeight::BOLD))
                .when_some(cell, |d, c| d.child(Inline::from_runs(&c.runs).render(cx))),
        );
    }
    div()
        .id("table-row")
        .role(Role::Row)
        .when(n == 0, |d| d.pt_3())
        .when(n + 1 == block.rows.len(), |d| d.pb_2())
        .text_size(ui_px(14.))
        .line_height(ui_px(21.))
        .overflow_x_scroll()
        .track_scroll(scroll)
        .child(row)
        .into_any_element()
}

pub(super) fn details(details: &[Detail]) -> Div {
    div()
        .mt_3()
        .flex()
        .flex_wrap()
        .gap_2()
        .children(details.iter().map(|detail| {
            card()
                .px_3()
                .py_2()
                .min_w_0()
                .max_w_full()
                .child(label(tr(&detail.label).to_owned()).whitespace_normal())
                .child(
                    div()
                        .text_size(ui_px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_normal()
                        .child(detail.value.clone()),
                )
        }))
}

impl Reader {
    pub(super) fn render(
        &self,
        index: usize,
        blocks: &[Block],
        cx: &Context<Desktop>,
    ) -> Option<AnyElement> {
        let &(block_index, n) = self.rows.get(index)?;
        let block = blocks.get(block_index)?;
        let body = || Inline::from_runs(&block.runs).render(cx);
        let row = match block.kind {
            BlockKind::Paragraph => div().pt_2().child(body()).into_any_element(),
            BlockKind::Heading => {
                let level = block.level.max(1);
                let size = [23., 20., 18., 17., 16., 15.][usize::from(level - 1)];
                heading_style()
                    .id("section")
                    .role(Role::Heading)
                    .aria_level(usize::from(level) + 1)
                    .pt_5()
                    .pb_1()
                    .text_size(px(size))
                    .line_height(px(size + 7.))
                    .when(level <= 2, |d| d.border_b_1().border_color(color(BORDER)))
                    .child(body())
                    .into_any_element()
            }
            BlockKind::Quote => div()
                .mt_3()
                .border_l_2()
                .border_color(color(ACCENT))
                .bg(color(SIDEBAR))
                .px_4()
                .py_2()
                .italic()
                .child(body())
                .into_any_element(),
            BlockKind::Bullet | BlockKind::Number => {
                let marker = if matches!(block.kind, BlockKind::Number) {
                    format!("{}.", block.number.max(1))
                } else {
                    ["•", "◦", "▪"][usize::from(block.level) % 3].to_owned()
                };
                div()
                    .id("list-item")
                    .role(Role::ListItem)
                    .flex()
                    .gap_2()
                    .pt_1()
                    .pl(px(18. * f32::from(block.level)))
                    .child(
                        div()
                            .min_w(px(20.))
                            .text_right()
                            .text_color(color(ACCENT))
                            .child(marker),
                    )
                    .child(div().flex_1().min_w_0().child(body()))
                    .into_any_element()
            }
            BlockKind::Rule => div()
                .pt_4()
                .pb_2()
                .child(div().h(px(1.)).bg(color(BORDER)))
                .into_any_element(),
            BlockKind::Table => table_row(block, n, cx),
        };
        Some(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> (Catalog, Page) {
        let doc = json!({"uuid":"Item.outer","name":"Map","parent":"Equipment","kind":"item",
            "access":"observer","managed":false,"links":[],"revision":"a".repeat(64)});
        let mut catalog: Catalog = serde_json::from_value(json!({
            "world":"island","user":"player","name":"Player","gm":false,"players":[],
            "docs":[doc],"truncated":false
        }))
        .expect("synthetic catalogue");
        assert!(catalog.validate());
        let mut page = doc;
        page["text"] = json!("Legacy item description");
        page["secret"] = json!("");
        (
            catalog,
            serde_json::from_value(page).expect("synthetic item"),
        )
    }

    #[test]
    fn actor_values_and_scene_images_require_live_authority() -> StorageResult<()> {
        let (mut catalog, mut page) = item();
        page.doc.kind = Kind::Actor;
        page.details = serde_json::from_value(json!([{"label":"Level","value":"2"}]))?;
        assert!(!validate(&mut page, &catalog));
        page.doc.access = Access::Owner;
        assert!(validate(&mut page, &catalog));
        catalog.offline = true;
        assert!(!validate(&mut page, &catalog));
        catalog.offline = false;
        page.details.clear();
        page.doc.kind = Kind::Scene;
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        page.map = Some(png.to_owned());
        assert!(!validate(&mut page, &catalog));
        catalog.gm = true;
        page.map = Some(png.to_owned());
        assert!(validate(&mut page, &catalog));
        assert!(page.image.is_some() && page.map.is_none());
        page.doc.uuid = "JournalEntry.port.JournalEntryPage.map".into();
        page.doc.kind = Kind::Journal;
        page.map = Some(png.into());
        assert!(validate(&mut page, &catalog));
        page.map = Some(png.into());
        catalog.gm = false;
        assert!(!validate(&mut page, &catalog));
        page.map = Some(png.into());
        catalog.gm = true;
        catalog.offline = true;
        assert!(!validate(&mut page, &catalog));
        Ok(())
    }

    #[test]
    fn foundry_scene_levels_are_live_gm_only_and_require_unique_ids() -> StorageResult<()> {
        let (mut catalog, mut page) = item();
        page.doc.kind = Kind::Scene;
        page.doc.uuid = "Scene.port".into();
        page.levels =
            serde_json::from_value(json!([{"id":"a","name":"Quay"},{"id":"b","name":"Attic"}]))?;
        page.level = Some("b".into());
        assert!(!validate(&mut page, &catalog));
        catalog.gm = true;
        assert!(validate(&mut page, &catalog));
        catalog.offline = true;
        assert!(!validate(&mut page, &catalog));
        catalog.offline = false;
        page.level = None;
        assert!(!validate(&mut page, &catalog));
        page.level = Some("missing".into());
        assert!(!validate(&mut page, &catalog));
        page.level = Some("a".into());
        page.levels[1].id = "a".into();
        assert!(!validate(&mut page, &catalog));
        Ok(())
    }

    #[test]
    fn pack_page_navigation_accounts_for_expanded_table_rows() -> StorageResult<()> {
        let (catalog, mut page) = item();
        page.doc.kind = Kind::Journal;
        page.doc.uuid = "Compendium.world.guide.JournalEntry.log".into();
        page.blocks = serde_json::from_value(json!([
            {"kind":"heading","level":2,"runs":[{"text":"Page one"}]},
            {"kind":"table","rows":[[{"runs":[{"text":"A"}]}],[{"runs":[{"text":"B"}]}]]},
            {"kind":"heading","level":2,"runs":[{"text":"Page two"}]}
        ]))?;
        page.pages = vec![0, 1];
        assert!(!validate(&mut page, &catalog));
        page.pages = vec![0, 2];
        assert!(validate(&mut page, &catalog));
        assert_eq!(page.pages, [1, 4]);
        Ok(())
    }

    #[test]
    fn supports_legacy_and_virtualises_structured_descriptions() -> StorageResult<()> {
        let (catalog, mut page) = item();
        assert!(validate(&mut page, &catalog));
        assert!(page.blocks.is_empty() && page.details.is_empty());
        assert_eq!(page.reader.scroll.item_count(), 2);
        page.details = serde_json::from_value(json!([{"label":"Weight","value":"1 lb"}]))?;
        page.blocks = serde_json::from_value(json!([
            {"kind":"heading","level":2,"runs":[{"text":"Chart"}]},
            {"kind":"quote","runs":[{"text":"Sail east."}]},
            {"kind":"rule"},
            {"kind":"bullet","level":0,"runs":[{"text":"Islands"}]},
            {"kind":"number","level":1,"number":4,"runs":[{"text":"Rocks"}]},
            {"kind":"table","rows":[
                [{"header":true,"runs":[{"text":"Island"}]},{"header":true,"runs":[{"text":"Distance"}]}],
                [{"runs":[{"text":"Mist"}]}]
            ]}
        ]))?;
        assert!(validate(&mut page, &catalog));
        assert_eq!(page.reader.scroll.item_count(), 9);
        assert_eq!(page.reader.rows[5..], [(5, 0), (5, 1)]);
        assert!(matches!(page.blocks[5].table, Some((2, _))));
        page.doc.kind = Kind::Journal;
        assert!(!validate(&mut page, &catalog));
        page.details.clear();
        assert!(validate(&mut page, &catalog));
        page.blocks[0].level = 7;
        assert!(!validate(&mut page, &catalog));
        Ok(())
    }

    #[test]
    fn inline_styles_and_links_keep_multibyte_boundaries() -> StorageResult<()> {
        let (catalog, mut page) = item();
        page.blocks = serde_json::from_value(json!([
            {"kind":"paragraph","runs":[
                {"text":"À bord ","bold":true,"italic":true,"underline":true},
                {"text":"地図","uuid":"Item.outer"},
                {"text":" label","uuid":"Item.unlisted"},
                {"text":" chart","href":"https://example.org/chart#west"},
                {"text":" term","link":true},
                {"text":" old","code":true,"strike":true}
            ]}
        ]))?;
        assert!(validate(&mut page, &catalog));
        let inline = Inline::from_runs(&page.blocks[0].runs);
        assert_eq!(inline.links.len(), 2);
        assert_eq!(&inline.text[inline.links[0].0.clone()], "地図");
        assert_eq!(&inline.text[inline.links[1].0.clone()], " chart");
        let style = inline.styles[0].1;
        assert_eq!(style.font_weight, Some(FontWeight::BOLD));
        assert_eq!(style.font_style, Some(FontStyle::Italic));
        assert!(style.underline.is_some());
        assert!(inline.styles[4].1.background_color.is_some());
        assert!(inline.styles[5].1.strikethrough.is_some());
        Ok(())
    }

    #[test]
    fn links_reject_unsafe_and_private_targets() {
        for raw in [
            "javascript:alert(1)",
            "file:///tmp/map",
            "http://example.org/",
            "https://user:password@example.org/",
            "https://localhost/",
            "https://0x7f000001/",
            "https://[::1]/",
            "https://book.lan/",
            "https://files.local/",
            "https://private.internal/",
            "https://example.org/?key=abc",
            "https://example.org/\n",
            "https://example.org/<tag>",
        ] {
            assert!(external_url(raw).is_none());
        }
        assert!(external_url(&format!("https://example.org/{}", "b".repeat(64))).is_none());
    }
}
