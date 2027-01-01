//! Campaign-scoped character editing. A lost grant or switched account drops
//! both the live list and any pending selection. Never submit on navigation.
use super::*;
use quill_sync::CharacterLevel;
use std::sync::mpsc::{Receiver, TryRecvError};
use uuid::Uuid;

type Reply = std::io::Result<Vec<CharacterLevel>>;
pub(super) struct Panel {
    account: String,
    campaign: String,
    generation: Uuid,
    waiting: Option<Receiver<Reply>>,
    rows: Option<Vec<CharacterLevel>>,
    selected: Option<(usize, Option<u8>)>,
}

impl Reader {
    pub(super) fn can_edit_campaign(&self) -> bool {
        self.remote
            && self.state.paired
            && self.state.status == Status::Connected
            && !self.state.account_id.is_empty()
            && self.campaign.as_ref().is_some_and(|id| {
                self.state.gm_campaigns.contains(id) && !self.state.campaign_paused(id)
            })
    }

    pub(super) fn current_roster(&self) -> bool {
        self.page == Page::CampaignSettings
            && self.can_edit_campaign()
            && self.roster.as_ref().is_some_and(|panel| {
                panel.account == self.state.account_id
                    && self.campaign.as_ref() == Some(&panel.campaign)
            })
    }

    pub(super) fn request_roster(&mut self, save: Option<Uuid>) {
        if self.page != Page::CampaignSettings || !self.can_edit_campaign() {
            return;
        }
        let (Some(campaign), Some(client)) = (&self.campaign, &self.client) else {
            return;
        };
        let edit = if let Some(generation) = save {
            let Some(panel) = self
                .roster
                .as_ref()
                .filter(|p| self.current_roster() && p.generation == generation)
            else {
                return;
            };
            let Some((index, level)) = panel.selected else {
                return;
            };
            let Some(row) = panel.rows.as_ref().and_then(|rows| rows.get(index)) else {
                return;
            };
            Some((row, level))
        } else {
            None
        };
        let account = self.state.account_id.clone();
        let waiting = Some(client.campaign_characters(&account, campaign, edit));
        self.roster = Some(Panel {
            account,
            campaign: campaign.clone(),
            generation: Uuid::new_v4(),
            waiting,
            rows: None,
            selected: None,
        });
    }

    pub(super) fn poll_roster(&mut self) -> bool {
        if !self.current_roster() {
            return self.roster.take().is_some();
        }
        let Some(panel) = self.roster.as_mut() else {
            return false;
        };
        let Some(request) = &panel.waiting else {
            return false;
        };
        panel.rows = match request.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok(rows)) => Some(rows),
            _ => None,
        };
        panel.waiting = None;
        true
    }

    pub(super) fn roster_panel(&self, cx: &Context<Self>) -> Div {
        let Some(panel) = self.roster.as_ref().filter(|_| self.current_roster()) else {
            return label(tr("Settings unavailable. Refresh before trying again."));
        };
        let generation = panel.generation;
        let controls = Controls::new(colours(), 1.);
        let header = div()
            .min_h(px(metrics::TOUCH))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.campaign_label().unwrap_or_default()),
            )
            .when(
                panel.waiting.is_none() && panel.selected.is_none(),
                |header| {
                    header.child(
                        controls
                            .tinted_icon_button(
                                "refresh-roster",
                                tr("Refresh"),
                                Glyph::Refresh.path(),
                                colours().accent,
                            )
                            .size(px(metrics::TOUCH))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |reader, _, _, cx| {
                                if reader.roster.as_ref().is_some_and(|p| {
                                    p.generation == generation && p.selected.is_none()
                                }) {
                                    reader.request_roster(None);
                                    cx.notify();
                                }
                            })),
                    )
                },
            );
        let body = div().flex().flex_col().gap_2().child(header);
        let Some(rows) = &panel.rows else {
            return body.child(label(tr(if panel.waiting.is_some() {
                "Loading…"
            } else {
                "Settings unavailable. Refresh before trying again."
            })));
        };
        body.child(label(format!("{} · {}", tr("Characters"), rows.len())))
            .children(rows.iter().enumerate().map(|(index, row)| {
                let mut view = card()
                    .child(div().font_weight(FontWeight::BOLD).child(row.name.clone()))
                    .child(label(format!("@{}", row.username)));
                let draft = panel.selected.filter(|(i, _)| *i == index);
                let current = draft.map_or(row.level, |(_, v)| v);
                if row.can_set_level && (panel.selected.is_none() || draft.is_some()) {
                    let update = cx.listener(move |reader, &chosen: &usize, _, cx| {
                        if reader.current_roster()
                            && let Some(p) = reader.roster.as_mut()
                            && p.generation == generation
                            && let Some(entry) = p.rows.as_ref().and_then(|rows| rows.get(index))
                            && chosen <= 20
                            && p.selected.is_none_or(|(i, _)| i == index)
                        {
                            let selected = (chosen != 0).then_some(chosen as u8);
                            p.selected = (selected != entry.level).then_some((index, selected));
                            cx.notify();
                        }
                    });
                    view = view.child(
                        controls.select(
                            ("campaign-level", index),
                            tr("Character level for {member}").replace("{member}", &row.name),
                            std::iter::once(tr("Not set").to_owned())
                                .chain((1..=20).map(|n| format!("{} {n}", tr("Level")))),
                            usize::from(current.unwrap_or(0)),
                            move |chosen, window, cx| update(&chosen, window, cx),
                        ),
                    );
                } else {
                    view = view.child(
                        label(format!(
                            "{} · {}",
                            tr("Level"),
                            current.map_or_else(|| tr("Not set").to_owned(), |n| n.to_string())
                        ))
                        .min_h(px(metrics::TOUCH))
                        .flex()
                        .items_center(),
                    );
                }
                view.when(draft.is_some(), |v| {
                    v.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Self::button("cancel-level", tr("Cancel"), false, cx, move |r| {
                                    if let Some(panel) =
                                        r.roster.as_mut().filter(|p| p.generation == generation)
                                    {
                                        panel.selected = None;
                                    }
                                })
                                .flex_1(),
                            )
                            .child(
                                Self::button("save-level", tr("Save"), true, cx, move |r| {
                                    r.request_roster(Some(generation))
                                })
                                .flex_1(),
                            ),
                    )
                })
            }))
            .when(panel.selected.is_none(), |v| {
                v.child(self.management_links(true, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_edit_needs_online_campaign_access_and_drops_late_results() {
        let mut reader = crate::tests::live();
        assert!(!reader.can_edit_campaign());
        reader.remote = true;
        let state = Arc::make_mut(&mut reader.state);
        state.account_id = "account".into();
        assert!(!reader.can_edit_campaign());
        Arc::make_mut(&mut Arc::make_mut(&mut reader.state).gm_campaigns).insert("a".into());
        assert!(reader.can_edit_campaign());
        reader.goto(Page::CampaignSettings);
        assert_eq!(reader.page, Page::CampaignSettings);
        let (tx, rx) = std::sync::mpsc::channel();
        reader.roster = Some(Panel {
            account: "account".into(),
            campaign: "a".into(),
            generation: Uuid::new_v4(),
            waiting: Some(rx),
            rows: None,
            selected: None,
        });
        assert!(reader.current_roster());
        let mut next = (*reader.state).clone();
        next.status = Status::Offline;
        reader.apply(Arc::new(next));
        assert!(reader.roster.is_none());
        assert!(!reader.can_edit_campaign());
        assert!(tx.send(Ok(vec![])).is_err());
        assert_ne!(reader.page, Page::CampaignSettings);
    }
}
