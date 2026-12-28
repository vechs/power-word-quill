//! On-demand GPUI surface. The portal owns navigation, permission checks and
//! keyboard semantics. This window sees only one visible neighbourhood and
//! its opaque, single-document button handles.
use gpui::{prelude::*, *};
use quill_ui::Controls;
use std::{
    borrow::Cow,
    cell::{Cell, OnceCell, RefCell},
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = pwqGraphPick)]
    fn pick(id: u32);
    #[wasm_bindgen(js_name = pwqGraphReady)]
    fn ready(ok: bool);
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    id: u32,
    title: String,
    category: String,
    origin: String,
}

#[derive(Default)]
struct Scene {
    cards: Vec<Card>,
    layout: Option<quill_design::graph::Scene>,
    theme: usize,
}

thread_local! {
    // Keep only the latest snapshot while the browser acquires a GPU device.
    static SCENE: RefCell<Scene> = RefCell::new(Scene::default());
    static REVISION: Cell<u64> = const { Cell::new(0) };
    static STARTED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: OnceCell<(AsyncWindowContext, Entity<Graph>)> = const { OnceCell::new() };
}

#[derive(Default)]
struct Graph {
    presented: Option<u64>,
}

impl Render for Graph {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        SCENE.with_borrow(|scene| {
            let p = super::palette(scene.theme);
            let container = div()
                .size_full()
                .overflow_hidden()
                .font_family(quill_ui::heading_family())
                .bg(rgb(p.paper))
                .text_color(rgb(p.text));
            let Some(layout) = scene.layout.as_ref() else {
                return container;
            };
            let revision = REVISION.get();
            if self.presented != Some(revision)
                && window.viewport_size().width > px(0.)
                && window.viewport_size().height > px(0.)
            {
                self.presented = Some(revision);
                window.on_next_frame(move |_, _| {
                    if REVISION.get() == revision {
                        ready(true);
                    }
                });
            }

            let ui = Controls::new(p, 1.);
            let cards = scene.cards.iter().map(|c| {
                (
                    c.id,
                    c.title.as_str(),
                    c.category.as_str(),
                    c.origin.as_str(),
                )
            });
            container.child(
                div()
                    .id("graph-viewport")
                    .size_full()
                    .overflow_scroll()
                    .child(ui.graph_scene(layout, cards, move |id| {
                        // Release GPUI's borrow before the portal switches documents.
                        wasm_bindgen_futures::spawn_local(async move {
                            if REVISION.get() == revision {
                                pick(id);
                            }
                        });
                    })),
            )
        })
    }
}

fn replace(scene: Scene) {
    REVISION.set(REVISION.get().wrapping_add(1));
    SCENE.set(scene);
    WINDOW.with(|slot| {
        if let Some((app, graph)) = slot.get()
            && app
                .clone()
                .update(|_, cx| graph.update(cx, |_, cx| cx.notify()))
                .is_err()
        {
            ready(false);
        }
    });
}

/// Replace the current graph. The hub comes first, followed by the visible
/// page of connections. Invalid input relinquishes the surface to the DOM.
#[wasm_bindgen]
pub fn graph_update(payload: &str, geometry: &str, theme: usize) {
    if let Ok(cards) = serde_json::from_str::<Vec<Card>>(payload)
        && let Ok(layout) = serde_json::from_str::<quill_design::graph::Scene>(geometry)
        && (1..=64).contains(&cards.len())
        && layout.positions.len() == cards.len()
        && layout.edges.len() <= 4096
        && (450.0..=4096.).contains(&layout.width)
        && (214.0..=7200.).contains(&layout.height)
        && layout.positions.iter().all(|p| {
            (0.0..=1.).contains(&p.x)
                && (0.0..=1.).contains(&p.y)
                && (0.01..=0.5).contains(&p.width)
                && (20.0..=128.).contains(&p.height)
        })
        && cards.iter().enumerate().all(|(i, card)| {
            card.id != 0 && !cards[..i].iter().any(|earlier| earlier.id == card.id)
        })
    {
        replace(Scene {
            cards,
            layout: Some(layout),
            theme,
        });
    } else {
        graph_clear();
        ready(false);
    }
}

/// Drop the authorised labels and invalidate pending clicks and first frames.
/// Keep the renderer alive for the next visit.
#[wasm_bindgen]
pub fn graph_clear() {
    replace(Scene::default());
}

/// Acquire the canvas and fonts exactly once, on the first graph visit.
#[wasm_bindgen]
pub fn launch_graph() {
    if STARTED.replace(true) {
        return;
    }
    gpui_platform::web_init();
    gpui_platform::single_threaded_web()
        .with_assets(quill_ui::Assets)
        .run(|cx| {
            if cx
                .text_system()
                .add_fonts(vec![
                    Cow::Borrowed(include_bytes!(
                        "../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"
                    )),
                    Cow::Borrowed(include_bytes!(
                        "../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf"
                    )),
                ])
                .is_err()
            {
                ready(false);
                return;
            }
            let opening = cx.open_window(WindowOptions::default(), |window, cx| {
                let host = cx.new(|_| Graph::default());
                WINDOW.with(|slot| {
                    slot.get_or_init(|| (window.to_async(cx), host.clone()));
                });
                host
            });
            cx.spawn(async move |_| {
                if opening.await.is_err() {
                    ready(false);
                }
            })
            .detach();
        });
}
