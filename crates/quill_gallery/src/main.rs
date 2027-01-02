//! Developer-only GPUI gallery. Run with --check to exercise real native
//! layout in a hidden window without reading campaigns or opening a server.
mod plugins;
#[cfg(feature = "screenshots")]
mod screenshots;

use gpui::{
    App, Bounds, Context, Div, QuitMode, Render, Role, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use quill_design::{Glyph, Palette, metrics, themes};
use quill_ui::{Assets, Controls};
use std::{cell::Cell, rc::Rc};

use quill_design::{navigation::KNOWLEDGE as PAGES, tools::Tool};

struct Gallery {
    theme: usize,
    light: bool,
    contrast: bool,
    enlarged: bool,
    page: usize,
    icon: Glyph,
    pinned: bool,
    revealed: bool,
    compact: bool,
    focused: bool,
    hidden: bool,
    player_expanded: bool,
    plugins_first: bool,
    preview: plugins::Preview,
    checks: Option<Rc<Cell<usize>>>,
}

impl Gallery {
    fn new() -> Self {
        Self {
            theme: themes()
                .iter()
                .position(|t| t.name == "Original Gold")
                .unwrap_or_default(),
            light: false,
            contrast: false,
            enlarged: false,
            page: 0,
            icon: Glyph::Add,
            pinned: true,
            revealed: false,
            compact: false,
            focused: false,
            hidden: false,
            player_expanded: false,
            plugins_first: std::env::args().any(|arg| arg == "--plugins"),
            preview: plugins::Preview::new(),
            checks: None,
        }
    }

    // Measure the actual GPUI layout at both text scales. Avoid a platform-
    // specific bitmap baseline that depends on installed fonts and DPI.
    fn check(window: &Window, cx: &Context<Self>) {
        cx.spawn_in(window, async move |weak, cx| {
            for (light, contrast, enlarged) in [
                (false, false, false),
                (true, false, true),
                (false, true, true),
            ] {
                let checks = Rc::new(Cell::new(0usize));
                weak.update(cx, |view, cx| {
                    if contrast || light {
                        let target = if contrast { Glyph::Graph } else { Glyph::Board };
                        view.page = PAGES
                            .iter()
                            .position(|(_, glyph)| *glyph == target)
                            .expect("Gallery page");
                    }
                    view.light = light;
                    view.contrast = contrast;
                    view.enlarged = enlarged;
                    view.preview.check(!enlarged);
                    view.checks = Some(Rc::clone(&checks));
                    cx.notify();
                })
                .expect("gallery");
                #[cfg(feature = "screenshots")]
                let preview = weak
                    .read_with(cx, |v, _| v.plugins_first)
                    .expect("gallery mode");
                cx.update(|window, app| {
                    // Clear any startup hover without moving the user's cursor.
                    #[cfg(feature = "screenshots")]
                    window.dispatch_mouse_move(gpui::point(px(-1.), px(-1.)), app);
                    window.refresh();
                    window.draw(app).clear(app);
                    #[cfg(feature = "screenshots")]
                    {
                        let scene = if preview && contrast {
                            "plugins-contrast-125"
                        } else if preview && light {
                            "plugins-light-125"
                        } else if preview {
                            "plugins-dark-100"
                        } else if contrast {
                            "graph-contrast-125"
                        } else if light {
                            "light-125"
                        } else {
                            "dark-100"
                        };
                        if let Err(error) = screenshots::check(window, scene) {
                            eprintln!("Gallery screenshot failed for {scene}. {error}");
                            std::process::exit(1);
                        }
                    }
                })
                .expect("window");
                assert!(checks.get() > 0, "tab bar was never drawn");
            }
            // The theme selector is the first tab stop. Dispatch real GPUI
            // actions, redrawing between events as the controlled picker opens.
            let initial = weak.read_with(cx, |v, _| v.theme).expect("initial theme");
            cx.update(|window, app| {
                window.blur(app);
                window.focus_next(app);
                window.draw(app).clear(app);
            })
            .expect("focus theme selector");
            for (last_key, expected) in [
                ("escape", initial),
                ("enter", (initial + 1) % themes().len()),
            ] {
                for key in ["enter", "down", last_key] {
                    cx.update(|window, app| {
                        window.dispatch_keystroke(
                            gpui::Keystroke::parse(key).expect("valid key"),
                            app,
                        );
                        window.draw(app).clear(app);
                    })
                    .expect("dispatch to theme selector");
                }
                assert_eq!(
                    weak.read_with(cx, |v, _| v.theme).expect("theme"),
                    expected,
                    "theme after {last_key}"
                );
            }
            println!("Gallery layout and theme picker passed in dark, light and high contrast.");
            cx.update(|_, app| app.quit()).expect("close gallery");
        })
        .detach();
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(metrics::GAP))
}

fn panel(p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.sidebar))
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = if self.contrast {
            Palette::high_contrast(self.light)
        } else {
            themes()[self.theme].palette(self.light)
        };
        let scale = if self.enlarged { 1.25 } else { 1. };
        let ui = Controls::new(p, scale);
        let set_theme = cx.listener(|this, i: &usize, _, cx| {
            this.theme = *i;
            this.contrast = false;
            cx.notify();
        });
        let settings = row()
            .child(ui.select(
                "theme",
                "Theme",
                themes().iter().map(|t| t.name),
                self.theme,
                move |i, w, cx| set_theme(&i, w, cx),
            ))
            .child(
                ui.choice("light", "Light", Some(Glyph::Sun.path()), self.light)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.light = !this.light;
                        cx.notify();
                    })),
            )
            .child(
                ui.choice("contrast", "High contrast", None, self.contrast)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.contrast = !this.contrast;
                        cx.notify();
                    })),
            )
            .child(
                ui.choice("scale", "125%", None, self.enlarged)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.enlarged = !this.enlarged;
                        cx.notify();
                    })),
            );
        let tabs = row()
            .when_some(self.checks.clone(), |row, checks| {
                row.on_children_prepainted(move |bounds, window, _| {
                    assert_eq!(bounds.len(), PAGES.len());
                    for tab in &bounds {
                        assert!(
                            tab.size.height >= px(metrics::CONTROL) && tab.size.height <= px(34.),
                            "unexpected tab height {tab:?}"
                        );
                        assert!(
                            tab.size.width > px(55.) && tab.right() <= window.viewport_size().width,
                            "clipped tab {tab:?}"
                        );
                    }
                    for pair in bounds.windows(2) {
                        assert!(
                            pair[0].right() < pair[1].left() && pair[0].top() == pair[1].top(),
                            "wrapped or overlapping tabs"
                        );
                    }
                    checks.set(checks.get() + 1);
                })
            })
            .id("pages")
            .role(Role::TabList)
            .children(PAGES.iter().enumerate().map(|(i, &(name, glyph))| {
                ui.tab(("page", i), name, glyph.path(), self.page == i)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = i;
                        cx.notify();
                    }))
            }));
        // Exercise the same graph outside Knowledge. No document type, query
        // or adapter is required to render a neighbourhood of controls.
        let node = |name: &'static str, glyph: Glyph| {
            ui.choice(
                (gpui::ElementId::from("graph-node"), name),
                name,
                Some(glyph.path()),
                glyph == self.icon,
            )
            .size_full()
            .justify_center()
            .bg(rgb(if glyph == self.icon {
                p.selected
            } else {
                p.panel
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.icon = glyph;
                cx.notify();
            }))
        };
        let tools = row().flex_wrap().children(
            [
                Tool::Edit,
                Tool::Copy,
                Tool::Refresh,
                Tool::Recenter,
                Tool::Arrange,
                Tool::Search,
                Tool::FindPath,
                Tool::Close,
                Tool::Visibility(self.revealed),
                Tool::CardDensity {
                    compact: self.compact,
                },
                Tool::ColumnFocus {
                    focused: self.focused,
                },
                Tool::EmptyColumns {
                    hidden: self.hidden,
                },
                Tool::NextSession,
                Tool::UseTemplate,
                Tool::AddToCalendar,
                Tool::PlayerDetails {
                    expanded: self.player_expanded,
                },
                Tool::NewEntry,
                Tool::ReadEntry,
                Tool::SavedViews,
                Tool::CopyLink,
                Tool::Remove,
                Tool::Back,
            ]
            .into_iter()
            .enumerate()
            .map(|(index, tool)| {
                let (label, glyph) = tool.presentation();
                row()
                    .child(
                        ui.icon_button(("tool", index), label, glyph.path())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                match tool {
                                    Tool::PlayerDetails { expanded } => {
                                        this.player_expanded = !expanded
                                    }
                                    Tool::Visibility(shown) => this.revealed = !shown,
                                    Tool::CardDensity { compact } => this.compact = !compact,
                                    Tool::ColumnFocus { focused } => this.focused = !focused,
                                    Tool::EmptyColumns { hidden } => this.hidden = !hidden,
                                    _ => {}
                                }
                                this.icon = glyph;
                                cx.notify();
                            })),
                    )
                    .child(ui.caption(label))
            }),
        );
        let buttons = row()
            .child(
                ui.action("primary", "New entry", self.icon.path())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.icon = Glyph::Add;
                        cx.notify();
                    })),
            )
            .child(
                ui.button("reset", "Reset gallery")
                    .on_click(cx.listener(|this, _, _, cx| {
                        *this = Self::new();
                        cx.notify();
                    })),
            )
            .child(
                ui.icon_button("toggle", "Toggle pin", Glyph::Pin.path())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pinned = !this.pinned;
                        cx.notify();
                    })),
            )
            .child(
                ui.checkbox("pinned", "Pinned", self.pinned)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pinned = !this.pinned;
                        cx.notify();
                    })),
            )
            .child(ui.caption(if self.pinned { "Pinned" } else { "Unpinned" }));
        let icons = row()
            .flex_wrap()
            .gap_1()
            .children(Glyph::ALL.iter().map(|&glyph| {
                let active = glyph == self.icon;
                ui.tinted_icon_button(
                    glyph.path(),
                    glyph.path(),
                    glyph.path(),
                    if active { p.accent } else { p.text },
                )
                .aria_toggled(active.into())
                .when(active, |b| b.bg(rgb(p.selected)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.icon = glyph;
                    cx.notify();
                }))
            }));
        div()
            .id("gallery")
            .size_full()
            .overflow_y_scroll()
            .bg(rgb(p.paper))
            .text_color(rgb(p.text))
            .text_size(px(metrics::BODY * scale))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_6()
                    .child(
                        row()
                            .justify_between()
                            .child(
                                row()
                                    .child(ui.glyph(Glyph::D20.path(), 25., p.accent))
                                    .child(ui.heading("PWQ Gallery")),
                            )
                            .child(settings),
                    )
                    .when(self.plugins_first, |page| {
                        page.child(self.plugin_panel(p, ui, cx))
                    })
                    .child(
                        panel(p)
                            .child(ui.heading("Navigation"))
                            .child(tabs)
                            .child(ui.caption(format!("Current page · {}", PAGES[self.page].0))),
                    )
                    .when(PAGES[self.page].1 == Glyph::Board, |page| {
                        let card = quill_design::knowledge::KnowledgeCard {
                            excerpt: "The lighthouse keeper found a key on the eastern pier."
                                .into(),
                            date: "12 October".into(),
                            links: Some(3),
                            origin: "PWQ".into(),
                            ..quill_design::knowledge::KnowledgeCard::compact(
                                "Item",
                                Glyph::Sword,
                                "The tide key",
                            )
                        };
                        page.child(panel(p).child(ui.knowledge_body(&card, p.secondary)))
                    })
                    .when(PAGES[self.page].1 == Glyph::Graph, |page| {
                        page.child(
                            panel(p)
                                .child(ui.caption("Select a node to change the action glyph"))
                                .child(div().h(px(360.)).child(quill_ui::neighbourhood(
                                    p,
                                    node("Preview", self.icon),
                                    PAGES.into_iter().map(|(label, glyph)| node(label, glyph)),
                                ))),
                        )
                    })
                    .child(
                        panel(p)
                            .child(ui.heading("Actions"))
                            .child(buttons)
                            .child(tools),
                    )
                    .child(
                        panel(p)
                            .child(ui.heading("Glyphs"))
                            .child(ui.caption(format!(
                                "Choose a glyph to preview on New entry · {}",
                                self.icon.path()
                            )))
                            .child(icons),
                    )
                    .when(!self.plugins_first, |page| {
                        page.child(self.plugin_panel(p, ui, cx))
                    }),
            )
    }
}

fn main() {
    let check = std::env::args().any(|arg| arg == "--check");
    let captures = std::env::var_os("PWQ_GALLERY_SNAPSHOTS").is_some();
    if std::env::var_os("PWQ_GALLERY_BASELINE").is_some() && !captures {
        eprintln!("Set PWQ_GALLERY_SNAPSHOTS to a new directory for current captures.");
        std::process::exit(2);
    }
    if captures && (!check || !cfg!(feature = "screenshots")) {
        eprintln!(
            "For gallery snapshots run cargo run --locked -p quill_gallery --features screenshots -- --check"
        );
        std::process::exit(2);
    }
    #[cfg(target_os = "linux")]
    let app = gpui_platform::linux(gpui::WindowingModes::WAYLAND);
    #[cfg(not(target_os = "linux"))]
    let app = gpui_platform::application();
    app.with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |app: &mut App| {
            gpui_base::init(app);
            let bounds = Bounds::centered(
                None,
                size(px(970.), px(if captures { 820. } else { 650. })),
                app,
            );
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.), px(450.))),
                show: !check,
                focus: !check,
                ..Default::default()
            };
            let opening = app.open_window(options, move |window, cx| {
                window.set_window_title("PWQ Gallery");
                let gallery = cx.new(|cx| {
                    if check {
                        Gallery::check(window, cx);
                    }
                    Gallery::new()
                });
                cx.new(|cx| gpui_base::Root::new(gallery, window, cx))
            });
            app.spawn(async move |_| {
                opening.await.expect("open gallery");
            })
            .detach();
            if !check {
                app.activate(true);
            }
        });
}
