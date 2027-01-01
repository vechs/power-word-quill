//! Offline credits shared with the manual and target-specific package notices.
use super::*;
use gpui::{ScrollStrategy, UniformListScrollHandle, uniform_list};
use std::{fs, path::Path};

const REPOSITORY: &str = "https://github.com/vechs/power-word-quill";
const MANUAL: &str = "https://vechs.github.io/power-word-quill/";
const MIT: &str = include_str!("../../../../LICENSE.md");
const APACHE: &str = include_str!("../../../../vendor/gpui/LICENSE-APACHE");
const CREDITS: &str = include_str!("../../assets/acknowledgements.json");

#[derive(serde::Deserialize)]
struct Credit {
    name: String,
    url: String,
    license: String,
    copyright: String,
    role: String,
}

struct Notice {
    name: String,
    license: String,
    url: String,
    role: String,
    text: SharedString,
}

impl Notice {
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || [&self.name, &self.license, tr(&self.role)]
                .iter()
                .any(|field| field.to_lowercase().contains(query))
    }
}

fn credits() -> Vec<Credit> {
    serde_json::from_str(CREDITS).expect("bundled credits")
}

// Ignore hard wraps in the shared templates so the reading pane can reflow them.
fn paragraphs(text: &str) -> SharedString {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(|paragraph| paragraph.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
        .into()
}

fn featured() -> Vec<Notice> {
    let mut notices = vec![Notice {
        name: "Power Word Quill".into(),
        license: "MIT".into(),
        url: REPOSITORY.into(),
        role: String::new(),
        text: paragraphs(MIT),
    }];
    notices.push(Notice {
        name: "Game content".into(),
        license: "Source notices".into(),
        url: REPOSITORY.into(),
        role: String::new(),
        text: paragraphs(include_str!("../../../quill_design/game-content.txt")),
    });
    for credit in credits() {
        let text = match credit.license.as_str() {
            "MIT" => MIT.replacen(
                MIT.lines().nth(2).expect("MIT attribution"),
                &credit.copyright,
                1,
            ),
            "Apache-2.0" => APACHE.replacen(
                APACHE.lines().next().expect("Apache attribution"),
                &credit.copyright,
                1,
            ),
            "OFL-1.1" => {
                include_str!("../../../../vendor/gpui/assets/fonts/ibm-plex-sans/license.txt")
                    .into()
            }
            _ => unreachable!("unknown bundled licence"),
        };
        notices.push(Notice {
            name: credit.name,
            url: credit.url,
            role: credit.role,
            license: credit.license,
            text: paragraphs(&text),
        });
    }
    notices
}

// Only follow regular files inside the installed package, never arbitrary paths
// from the tab-separated Cargo inventory. Retain packages missing full notices.
fn notice_text(path: &Path) -> String {
    let mut files = Vec::new();
    for file in fs::read_dir(path).into_iter().flatten().flatten() {
        if let Ok(kind) = file.file_type() {
            if kind.is_dir() {
                files.push(notice_text(&file.path()));
            } else if kind.is_file()
                && let Ok(bytes) = fs::read(file.path())
            {
                files.push(format!(
                    "{}\n\n{}",
                    file.file_name().to_string_lossy(),
                    String::from_utf8_lossy(&bytes)
                ));
            }
        }
    }
    files.sort();
    files.join("\n\n")
}

fn package_notices(root: &Path) -> io::Result<Vec<Notice>> {
    let packages = fs::read_to_string(root.join("rust-packages.txt"))?;
    let mut list = Vec::new();
    for row in packages.lines() {
        let mut fields = row.splitn(3, '\t');
        let (Some(name), Some(license), Some(url)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_+.".contains(&c))
            || name.starts_with('.')
        {
            continue;
        }
        let directory = root.join("rust").join(name);
        let mut text = if directory.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            notice_text(&directory)
        } else {
            String::new()
        };
        if name.starts_with("earshot-") && text.is_empty() {
            text = fs::read_to_string(root.join("Earshot.txt")).unwrap_or_default();
        }
        list.push(Notice {
            name: name.into(),
            license: license.into(),
            url: url.into(),
            role: String::new(),
            text: text.into(),
        });
    }
    let embedded = credits();
    let mut folders = vec![root.to_owned()];
    if cfg!(target_os = "macos") {
        folders.push(root.join("../FFmpeg"));
    }
    for folder in folders {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".txt")
                || matches!(
                    name.as_str(),
                    "rust-packages.txt" | "Whisper.txt" | "whisper-cpp.txt"
                )
                || embedded
                    .iter()
                    .any(|c| c.name == name.trim_end_matches(".txt"))
                || !file.file_type().is_ok_and(|t| t.is_file())
            {
                continue;
            }
            if let Ok(text) = fs::read_to_string(file.path()) {
                list.push(Notice {
                    name: name.trim_end_matches(".txt").into(),
                    url: String::new(),
                    role: String::new(),
                    license: String::new(),
                    text: text.into(),
                });
            }
        }
    }
    list.sort_by_cached_key(|item| item.name.to_lowercase());
    Ok(list)
}

fn installed() -> Option<Vec<Notice>> {
    [
        "../Resources/Licenses",
        "licenses",
        "../share/licenses/power-word-quill",
    ]
    .into_iter()
    .find_map(|dir| {
        let index = media::packaged_file(&format!("{dir}/rust-packages.txt"))?;
        package_notices(index.parent()?).ok()
    })
}

pub(super) struct About {
    pub parent: Option<Box<Dialog>>,
    pub previous: Option<FocusHandle>,
    filter: Field,
    _changes: Subscription,
    items: Vec<Notice>,
    matches: Vec<usize>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    packaged: Option<bool>,
}

impl Desktop {
    pub(super) fn show_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_recording_key(cx);
        let filter = field("", cx);
        let id = filter.entity_id();
        let changes = cx.subscribe(&filter, |v, _, _: &TextChanged, cx| {
            if let Some(Dialog::About(about)) = &mut v.dialog {
                about.search(cx);
                cx.notify();
            }
        });
        let items = featured();
        self.dialog = Some(Dialog::About(About {
            parent: self.dialog.take().map(Box::new),
            previous: window.focused(cx),
            filter: filter.clone(),
            _changes: changes,
            matches: (0..items.len()).collect(),
            items,
            selected: Some(0),
            scroll: UniformListScrollHandle::new(),
            packaged: None,
        }));
        window.focus(&filter.focus_handle(cx), cx);
        cx.spawn(async move |this, cx| {
            let packages = cx.background_executor().spawn(async { installed() }).await;
            let _ = this.update(cx, |v, cx| {
                let mut dialog = v.dialog.as_mut();
                if let Some(Dialog::Shortcuts(guide)) = dialog {
                    dialog = guide.parent.as_deref_mut();
                }
                if let Some(Dialog::About(about)) = dialog
                    && about.filter.entity_id() == id
                {
                    about.packaged = Some(packages.is_some());
                    if let Some(entries) = packages {
                        about.items.extend(entries);
                        about.search(cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

impl About {
    fn search(&mut self, cx: &gpui::App) {
        let query = self.filter.read(cx).as_str().trim().to_lowercase();
        self.matches = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| entry.matches(&query).then_some(index))
            .collect();
        if self.selected.is_none_or(|i| !self.matches.contains(&i)) {
            self.selected = self.matches.first().copied();
        }
        if !self.matches.is_empty() {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
    }

    fn row(&self, n: usize, cx: &Context<Desktop>) -> Stateful<Div> {
        let index = self.matches[n];
        let item = &self.items[index];
        let active = self.selected == Some(index);
        control(("credit", index))
            .w_full()
            .h(px(42.))
            .flex()
            .items_center()
            .gap_1()
            .aria_label(format!("{} {}", item.name, item.license))
            .aria_expanded(active)
            .when(active, |b| b.bg(color(BORDER)).text_color(color(ACCENT)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(item.name.clone()))
                    .child(label(item.license.clone()).truncate()),
            )
            .child(glyph(
                if active {
                    "chevron-down.svg"
                } else {
                    "chevron-right.svg"
                },
                12.,
                MUTED,
            ))
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(Dialog::About(about)) = &mut v.dialog {
                    about.selected = (!active).then_some(index);
                    cx.notify();
                }
            }))
    }

    pub(super) fn form(&self, cx: &Context<Desktop>) -> Div {
        let mut version = format!("v{}", env!("CARGO_PKG_VERSION"));
        if let Some(sha) = option_env!("PWQ_GIT_REVISION") {
            version.push_str(&format!(" · {}", &sha[..7]));
        }
        let list = uniform_list(
            "credits",
            self.matches.len(),
            cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                let Some(Dialog::About(about)) = &v.dialog else {
                    return vec![];
                };
                range.map(|n| about.row(n, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .w(px(245.))
        .h_full();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(theme::brand_mark(48.))
                    .child(
                        div()
                            .flex_1()
                            .child(heading_style().child("Power Word Quill"))
                            .child(label(version))
                            .child(label(MIT.lines().nth(2).unwrap_or_default())),
                    )
                    .child(
                        button("project", "GitHub")
                            .bg(color(BACKGROUND))
                            .text_color(color(ACCENT))
                            .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
                    )
                    .child(
                        button("manual", tr("Documentation"))
                            .bg(color(BACKGROUND))
                            .text_color(color(ACCENT))
                            .on_click(|_, _, cx| cx.open_url(MANUAL)),
                    ),
            )
            .child(
                div()
                    .mt_1()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!(
                        "{} · {}",
                        tr("Acknowledgements"),
                        self.matches.len()
                    )),
            )
            .child(input(
                "licence-search",
                &self.filter,
                tr("Search projects or licences…"),
            ))
            .when(self.packaged == Some(false), |row| {
                row.child(label(tr(
                    "Only built-in credits are available in this build.",
                )))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .h(px(274.))
                    .flex_none()
                    .when_else(
                        self.matches.is_empty(),
                        |row| row.child(label(tr("No matching projects"))),
                        |row| row.child(list),
                    )
                    .when_some(self.selected, |row, index| {
                        let item = &self.items[index];
                        let url = item.url.clone();
                        row.child(
                            div()
                                .id(("notice", index))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .bg(color(BACKGROUND))
                                .rounded_md()
                                .overflow_y_scroll()
                                .p_3()
                                .text_size(ui_px(12.))
                                .line_height(ui_px(17.))
                                .child(
                                    div()
                                        .text_size(ui_px(14.))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(item.name.clone()),
                                )
                                .when(!item.role.is_empty(), |d| {
                                    d.child(label(tr(&item.role).to_owned()))
                                })
                                .when(url.starts_with("https://") && index != 0, |d| {
                                    d.child(
                                        button("credit-source", tr("Project website"))
                                            .my_1()
                                            .text_color(color(ACCENT))
                                            .on_click(move |_, _, cx| cx.open_url(&url)),
                                    )
                                })
                                .child(div().mt_1().whitespace_normal().child(
                                    if item.text.is_empty() {
                                        tr("The package did not include a licence file.").into()
                                    } else {
                                        item.text.clone()
                                    },
                                )),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_notices_are_searchable_and_keep_their_own_attributions() {
        let list = featured();
        assert_eq!(list[0].text, paragraphs(MIT));
        let handy = list.iter().find(|n| n.matches("handy")).expect("Handy");
        assert!(handy.text.contains("2025 CJ Pais"));
        assert!(!handy.text.contains("James Mittermair"));
        assert!(handy.text.contains("Permission is hereby granted"));
        assert!(
            list.iter()
                .any(|n| n.matches("mit") && n.text.contains("pyke.io"))
        );
        assert!(
            list.iter()
                .any(|n| n.matches("apache") && n.text.contains("Zed Industries"))
        );
        assert!(list.iter().all(|n| n.url.starts_with("https://")));
    }

    #[test]
    fn package_inventory_keeps_missing_notices_and_nested_licences() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir_all(root.join("rust/abc-1.0/sub"))?;
        fs::write(root.join("rust/abc-1.0/sub/LICENSE"), "An example notice")?;
        fs::write(
            root.join("rust-packages.txt"),
            "zzz-2.0\tISC\t\nabc-1.0\tMIT\thttps://example.com\n../outside\tISC\t\n",
        )?;
        fs::write(root.join("LLVM.txt"), "Native attribution")?;
        let list = package_notices(root)?;
        assert_eq!(list.len(), 3);
        assert!(list[0].text.contains("An example notice"));
        assert!(list[1].matches("llvm"));
        assert_eq!(list[2].license, "ISC");
        assert!(list[2].text.is_empty());
        Ok(())
    }
}
