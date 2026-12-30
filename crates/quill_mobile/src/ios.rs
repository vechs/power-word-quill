//! iOS foreground-only server reader. UIKit owns secure input and lifecycle.
//! Rendering has access to the current snapshot, never to a device token.
use super::*;
use quill_sync::{ForegroundReader, Line, Workspace};
use std::{
    io,
    sync::{LazyLock, Mutex},
};

#[cfg(target_os = "ios")]
mod bridge;

#[cfg(target_os = "ios")]
static DRAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

enum Screen {
    SignedOut,
    Loading,
    Failed,
    Workspaces(Vec<Workspace>),
    Sessions(Workspace, Vec<Session>),
    Transcript(Workspace, Session, Arc<Vec<Line>>),
}

#[derive(Clone)]
enum Route {
    Workspaces,
    Sessions(Workspace),
    Transcript(Workspace, Session),
}

impl Route {
    fn load(self, client: &ForegroundReader) -> io::Result<Screen> {
        match self {
            Self::Workspaces => client.workspaces().map(Screen::Workspaces),
            Self::Sessions(workspace) => {
                let entries = client.sessions(&workspace)?;
                Ok(Screen::Sessions(workspace, entries))
            }
            Self::Transcript(workspace, session) => {
                let (fresh, lines) = client.transcript(&workspace, &session)?;
                Ok(Screen::Transcript(workspace, fresh, Arc::new(lines)))
            }
        }
    }
}

struct Foreground {
    generation: u64,
    screen: Arc<Screen>,
    client: Option<Arc<ForegroundReader>>,
}

impl Foreground {
    fn empty() -> Self {
        Self {
            generation: 0,
            screen: Arc::new(Screen::SignedOut),
            client: None,
        }
    }

    fn replace(&mut self, screen: Screen) {
        if matches!(screen, Screen::SignedOut | Screen::Failed)
            && let Some(client) = self.client.take()
        {
            client.close();
        }
        self.generation = self.generation.wrapping_add(1);
        self.screen = Arc::new(screen);
    }

    fn finish(&mut self, generation: u64, screen: Screen) {
        if self.generation == generation && matches!(*self.screen, Screen::Loading) {
            self.replace(screen);
        }
    }
}

static STATE: LazyLock<Mutex<Foreground>> = LazyLock::new(|| Mutex::new(Foreground::empty()));

fn connect(origin: &str, token: String) {
    let Ok(mut state) = STATE.lock() else { return };
    state.replace(Screen::SignedOut);
    let Ok(reader) = ForegroundReader::new(origin, token) else {
        state.replace(Screen::Failed);
        return;
    };
    state.client = Some(Arc::new(reader));
    let generation = state.generation;
    drop(state);
    navigate(generation, Route::Workspaces);
}

fn disconnect() {
    if let Ok(mut state) = STATE.lock() {
        state.replace(Screen::SignedOut);
    }
}

fn navigate(generation: u64, route: Route) {
    let Ok(mut state) = STATE.lock() else { return };
    if state.generation != generation {
        return;
    }
    let Some(client) = state.client.as_ref().map(Arc::clone) else {
        return;
    };
    state.replace(Screen::Loading);
    let pending = state.generation;
    if std::thread::Builder::new()
        .name("pwq-foreground".into())
        .spawn(move || {
            let screen = route.load(&client).unwrap_or(Screen::Failed);
            if let Ok(mut state) = STATE.lock() {
                state.finish(pending, screen);
            }
        })
        .is_err()
    {
        state.finish(pending, Screen::Failed);
    }
}

struct View {
    generation: u64,
    rows: ListState,
}

impl View {
    fn start(cx: &Context<Self>) -> Self {
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                if weak
                    .update(cx, |view, cx| {
                        if STATE.lock().is_ok_and(|s| s.generation != view.generation) {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            generation: 0,
            rows: ListState::new(0, ListAlignment::Top, px(180.)),
        }
    }
}

fn link(index: usize, text: String, generation: u64, route: Route) -> impl IntoElement {
    card()
        .id(("ios-open", index))
        .role(Role::Button)
        .aria_label(text.clone())
        .min_h(px(48.))
        .child(text)
        .on_click(move |_, _, _| navigate(generation, route.clone()))
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (generation, screen) = STATE
            .lock()
            .map(|s| (s.generation, Arc::clone(&s.screen)))
            .unwrap_or_else(|_| (0, Arc::new(Screen::SignedOut)));
        #[cfg(target_os = "ios")]
        DRAWN.store(generation, std::sync::atomic::Ordering::Release);
        if self.generation != generation {
            self.generation = generation;
            let count = if let Screen::Transcript(_, _, rows) = &*screen {
                rows.len()
            } else {
                0
            };
            self.rows = ListState::new(count, ListAlignment::Top, px(180.));
        }
        let page = div()
            .flex()
            .flex_col()
            .gap_2()
            .size_full()
            .p_3()
            .bg(rgb(colours().paper))
            .text_color(rgb(colours().text))
            .text_size(px(16.));
        let scroll = || {
            div()
                .id("ios-library")
                .overflow_y_scroll()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_2()
        };
        match &*screen {
            Screen::SignedOut => page.child(label("Sign in to PWQ Server to read sessions.")),
            Screen::Loading => page.child(label("Loading…")),
            Screen::Failed => page.child(label(
                "Could not open the library. Check access and sign in again.",
            )),
            Screen::Workspaces(workspaces) => page
                .child(title("Workspaces"))
                .when(workspaces.is_empty(), |p| {
                    p.child(label("No workspaces available."))
                })
                .child(
                    scroll().children(workspaces.iter().enumerate().map(|(i, w)| {
                        link(i, w.name.clone(), generation, Route::Sessions(w.clone()))
                    })),
                ),
            Screen::Sessions(workspace, sessions) => page
                .child(link(
                    0,
                    "‹ Workspaces".into(),
                    generation,
                    Route::Workspaces,
                ))
                .child(title(workspace.name.clone()))
                .when(sessions.is_empty(), |p| {
                    p.child(label("No sessions to read yet."))
                })
                .child(scroll().children(sessions.iter().enumerate().map(|(i, s)| {
                    link(
                        i + 1,
                        format!("{} · {}", s.campaign, s.name),
                        generation,
                        Route::Transcript(workspace.clone(), s.clone()),
                    )
                }))),
            Screen::Transcript(workspace, session, entries) => {
                let rows = Arc::clone(entries);
                page.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(link(
                            0,
                            "‹ Sessions".into(),
                            generation,
                            Route::Sessions(workspace.clone()),
                        ))
                        .child(
                            // The UIKit host has no GPUI SVG asset source.
                            card()
                                .id("ios-refresh")
                                .role(Role::Button)
                                .aria_label(tr("Refresh"))
                                .min_h(px(metrics::TOUCH))
                                .min_w(px(metrics::TOUCH))
                                .items_center()
                                .justify_center()
                                .child("↻")
                                .on_click({
                                    let route =
                                        Route::Transcript(workspace.clone(), session.clone());
                                    move |_, _, _| navigate(generation, route.clone())
                                }),
                        ),
                )
                .child(title(session.name.clone()))
                .child(label(format!("{} · {}", workspace.name, session.campaign)))
                .when(rows.is_empty(), |p| {
                    p.child(label("No transcript entries available."))
                })
                .child(
                    list(self.rows.clone(), move |index, _, _| {
                        let Some(line) = rows.get(index) else {
                            return div().into_any_element();
                        };
                        let details = [
                            line.actor.as_deref().unwrap_or_default(),
                            corrections::classification(&line.tag),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                        div()
                            .id(("ios-line", index))
                            .role(Role::Group)
                            .aria_label(library::row_summary(line, &details))
                            .pb_2()
                            .child(
                                card()
                                    .child(library::heading(&line.speaker, &line.time))
                                    .when(!details.is_empty(), |r| r.child(label(details)))
                                    .child(line.text.clone()),
                            )
                            .into_any_element()
                    })
                    .w_full()
                    .flex_1()
                    .min_h_0(),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_out_discards_late_responses_and_previous_account() {
        let _startup = View::start;
        connect("http://example.test", "synthetic".into());
        assert!(matches!(
            *STATE.lock().expect("state").screen,
            Screen::Failed
        ));
        disconnect();
        let mut state = Foreground::empty();
        state.client = Some(Arc::new(
            ForegroundReader::new("https://example.test", "fixture".into()).expect("origin"),
        ));
        state.replace(Screen::Loading);
        let stale = state.generation;
        state.replace(Screen::SignedOut);
        state.finish(stale, Screen::Workspaces(Vec::new()));
        assert!(state.client.is_none() && matches!(*state.screen, Screen::SignedOut));
        state.replace(Screen::Loading);
        state.finish(stale, Screen::Failed);
        assert!(matches!(*state.screen, Screen::Loading));
        state.finish(state.generation, Screen::Workspaces(Vec::new()));
        assert!(matches!(*state.screen, Screen::Workspaces(_)));
    }
}
