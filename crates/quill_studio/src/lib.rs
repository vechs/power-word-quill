//! Developer Knowledge host and optional web portal renderer.
//! Only the browser controller communicates with the server.
use gpui::{prelude::*, *};
use gpui_base::input::{InputEvent, InputState, TextareaState};
use quill_design::{Glyph, Palette, original_gold};
use quill_ui::Controls;
use quill_views::Knowledge;

#[cfg(target_family = "wasm")]
mod web;

#[cfg(all(feature = "portal", any(target_family = "wasm", test)))]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "Native unit tests exercise only the field codecs")
)]
mod portal;

struct Draft {
    id: String,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    error: bool,
}

fn palette(index: usize) -> Palette {
    match index {
        1 => original_gold(true),
        2 => Palette::high_contrast(false),
        _ => original_gold(false),
    }
}

struct Studio {
    theme: usize,
    view: Entity<Knowledge>,
    search: Entity<InputState>,
    draft: Option<Draft>,
}

impl Studio {
    fn mount(model: Knowledge, window: &mut Window, cx: &mut Context<Self>) -> Self {
        quill_ui::apply_theme(palette(0), gpui_base::ThemeAppearance::Dark, cx);
        let view = cx.new(|_| model);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search campaign"));
        cx.subscribe(&search, |host, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = field.read(cx).value().to_string();
                host.view.update(cx, |view, cx| {
                    view.set_search(&query);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.observe_in(&view, window, |host, entity, window, cx| {
            let view = entity.read(cx);
            if let Some((id, title, body)) = view.editor_request() {
                if host.draft.is_none() {
                    let id = id.to_owned();
                    let title = title.to_owned();
                    let body = body.to_owned();
                    let title = cx.new(|cx| {
                        InputState::new(window, cx)
                            .default_value(title)
                            .placeholder("Title")
                    });
                    let body = cx.new(|cx| {
                        TextareaState::new(window, cx)
                            .default_value(body)
                            .placeholder("Write an entry…")
                            .auto_grow(6, 14)
                    });
                    window.focus(&title.focus_handle(cx), cx);
                    host.draft = Some(Draft {
                        id,
                        title,
                        body,
                        error: false,
                    });
                }
            } else {
                host.draft = None;
                if view.search().is_empty() && !host.search.read(cx).value().is_empty() {
                    host.search.update(cx, |s, cx| s.set_value("", window, cx));
                }
            }
            cx.notify();
        })
        .detach();
        Self {
            view,
            search,
            draft: None,
            theme: 0,
        }
    }

    fn finish(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let title = draft.title.read(cx).value().to_string();
        let body = draft.body.read(cx).value().to_string();
        draft.error = !self.view.update(cx, |view, cx| {
            if save {
                if !view.save(&draft.id, &title, &body) {
                    return false;
                }
            } else {
                view.cancel_edit();
            }
            cx.notify();
            true
        });
        cx.notify();
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_family = "wasm")]
        web::frame(window, self.view.read(cx), self.draft.is_some(), self.theme);
        #[cfg(not(target_family = "wasm"))]
        let _ = window;
        let p = palette(self.theme);
        let ui = Controls::new(p, 1.);
        let set_theme = cx.listener(|host, index: &usize, _, cx| {
            host.theme = *index;
            let appearance = if *index == 1 {
                gpui_base::ThemeAppearance::Light
            } else {
                gpui_base::ThemeAppearance::Dark
            };
            quill_ui::apply_theme(palette(*index), appearance, cx);
            host.view.update(cx, |view, cx| {
                view.set_palette(palette(*index));
                cx.notify();
            });
        });
        let shell = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.paper))
            .text_color(rgb(p.text))
            .text_size(px(15.))
            .line_height(px(22.));
        let field = || {
            div()
                .rounded_md()
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.border))
                .px_3()
                .py_2()
        };
        if let Some(draft) = &self.draft {
            return shell.p_6().items_center().child(
                div()
                    .w_full()
                    .max_w(px(780.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(ui.heading(if draft.id.is_empty() {
                        "New entry"
                    } else {
                        "Edit entry"
                    }))
                    .child(ui.caption("Temporary draft  ·  Changes reset when this window closes"))
                    .child("Title")
                    .child(field().child(draft.title.clone()))
                    .child("Body")
                    .child(field().child(draft.body.clone()))
                    .when(draft.error, |el| {
                        el.child(
                            div()
                                .text_color(rgb(p.danger))
                                .child("Enter a title to save this entry."),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                ui.button("cancel", "Cancel")
                                    .on_click(cx.listener(|s, _, _, cx| s.finish(false, cx))),
                            )
                            .child(
                                ui.action("save", "Save draft", Glyph::Check.path())
                                    .on_click(cx.listener(|s, _, _, cx| s.finish(true, cx))),
                            ),
                    ),
            );
        }
        shell
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .px_4()
                    .py_2()
                    .gap_3()
                    .bg(rgb(p.sidebar))
                    .child(ui.glyph(Glyph::D20.path(), 22., p.accent))
                    .child(self.view.read(cx).campaign().to_owned())
                    .child(ui.caption(if self.view.read(cx).is_read_only() {
                        "Preview  ·  Read only"
                    } else {
                        "Preview  ·  Temporary edits"
                    }))
                    .child(div().flex_1())
                    .child(ui.select(
                        "theme",
                        "Colour scheme",
                        ["Original Gold", "Light", "High contrast"],
                        self.theme,
                        move |index, w, cx| set_theme(&index, w, cx),
                    ))
                    .child(
                        field()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w(px(300.))
                            .child(ui.glyph(Glyph::Search.path(), 16., p.muted))
                            .child(div().flex_1().min_w_0().child(self.search.clone())),
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.view.clone()))
    }
}

/// Run the native preview against the same synthetic snapshot as the browser.
///
/// # Errors
/// The bundled fixture must be a valid Knowledge snapshot.
#[cfg(not(target_family = "wasm"))]
pub fn preview() -> Result<(), &'static str> {
    let model = Knowledge::from_json(include_str!(
        "../../quill_server/web/demo/lantern-coast.json"
    ))?;
    #[cfg(target_os = "linux")]
    let app = gpui_platform::linux(gpui::WindowingModes::WAYLAND);
    #[cfg(not(target_os = "linux"))]
    let app = gpui_platform::application();
    app.with_assets(quill_ui::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_base::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1360.), px(850.)),
                    cx,
                ))),
                ..Default::default()
            };
            let opening = cx.open_window(options, move |window, cx| {
                window.set_window_title("PWQ Knowledge Preview");
                let host = cx.new(|cx| Studio::mount(model, window, cx));
                cx.new(|cx| gpui_base::Root::new(host, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(err) = opening.await {
                    eprintln!("Unable to open preview. {err}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    Ok(())
}
