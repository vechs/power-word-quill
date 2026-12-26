//! Opt-in only. The panel owns the sender so replacing a draft, switching
//! account or dropping the window also wakes the task to release its lease.
use super::*;
use std::cell::Cell;
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Presence {
    rendered: Cell<bool>,
    current: Option<Lease>,
}

struct Lease {
    id: Uuid,
    others: Option<u64>,
    _close: oneshot::Sender<()>,
}

#[derive(Deserialize)]
struct Count {
    others: Option<u64>,
}

impl Presence {
    fn finish_frame(&mut self, visible: bool) {
        if !self.rendered.replace(false) || !visible {
            self.current = None;
        }
    }
}

impl Materials {
    pub(in crate::ui) fn finish_review_frame(&mut self, visible: bool) {
        if let Some(panel) = self.review.as_mut() {
            panel.presence.finish_frame(visible);
        }
    }
}

impl Panel {
    pub(super) fn presence_controls(&self, cx: &Context<Desktop>) -> Div {
        self.presence.rendered.set(true);
        let anchor = self.anchor;
        let (title, message) = match &self.presence.current {
            None => (
                tr("Review together"),
                tr("Others see a count only.").to_string(),
            ),
            Some(lease) => (
                tr("Leave review count"),
                lease.others.map_or_else(
                    || tr("Connecting…").to_owned(),
                    |others| format!("{} · {others}", tr("Other reviewers")),
                ),
            ),
        };
        row()
            .flex_wrap()
            .gap_2()
            .child(button("review-count", title).on_click(
                cx.listener(move |app: &mut Desktop, _, _, cx| app.toggle_review_count(anchor, cx)),
            ))
            .child(label(message))
    }
}

impl Desktop {
    fn toggle_review_count(&mut self, anchor: Anchor, cx: &mut Context<Self>) {
        let Some(target) = remote::Target::open(self) else {
            return;
        };
        let Some(api) = self.server.client_for(&target.url, &target.stop) else {
            return;
        };
        let Some(snapshot) = self.materials.server() else {
            return;
        };
        if anchor
            .current(snapshot)
            .is_none_or(|item| item.visibility == Audience::Private)
        {
            return;
        }
        let Some(panel) = self
            .materials
            .review
            .as_mut()
            .filter(|p| p.anchor == anchor)
        else {
            return;
        };
        cx.notify();
        if panel.presence.current.take().is_some() {
            return;
        }
        let (close, mut ended) = oneshot::channel();
        let lease = Uuid::new_v4();
        panel.presence.current = Some(Lease {
            id: lease,
            others: None,
            _close: close,
        });
        let runtime = self.runtime.clone();
        let path = format!("{}/{}/review/presence", target.path(), anchor.id);
        cx.spawn(async move |this, cx| {
            let send = |active: bool| {
                let api = api.clone();
                let path = path.clone();
                runtime.spawn_blocking(move || {
                    api.put_json::<Count>(
                        &path,
                        &json!({"base":anchor.base,"lease":lease,"active":active}),
                    )
                    .ok()
                    .and_then(|count| count.others)
                })
            };
            while matches!(ended.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                let others = send(true).await.ok().flatten();
                let keep = this
                    .update(cx, |app, cx| {
                        let same_target =
                            remote::Target::open(app).is_some_and(|t| target.same(&t));
                        let Some(panel) =
                            app.materials.review.as_mut().filter(|p| p.anchor == anchor)
                        else {
                            return false;
                        };
                        let Some(current) =
                            panel.presence.current.as_mut().filter(|c| c.id == lease)
                        else {
                            return false;
                        };
                        if !same_target || others.is_none() {
                            panel.presence.current = None;
                            if same_target {
                                app.inform(
                                    tr("Review count unavailable. You can continue editing."),
                                    cx,
                                );
                            }
                            cx.notify();
                            return false;
                        }
                        if current.others != others {
                            current.others = others;
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
                tokio::select! {
                    _ = &mut ended => break,
                    _ = cx.background_executor().timer(std::time::Duration::from_secs(15)) => {}
                }
            }
            // Leave only after the in-flight join has returned. A lost reply,
            // revoked token or abrupt process exit is covered by the server TTL.
            let _ = send(false).await;
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presence_ends_if_the_review_is_hidden_or_the_window_deactivates() {
        for active in [false, true] {
            let mut presence = Presence::default();
            let (close, mut ended) = oneshot::channel();
            presence.current = Some(Lease {
                id: Uuid::new_v4(),
                others: Some(1),
                _close: close,
            });
            presence.rendered.set(true);
            presence.finish_frame(true);
            assert!(presence.current.is_some() && !presence.rendered.get());
            presence.rendered.set(!active);
            presence.finish_frame(active);
            assert!(presence.current.is_none());
            assert_eq!(ended.try_recv(), Err(oneshot::error::TryRecvError::Closed));
        }
    }
}
