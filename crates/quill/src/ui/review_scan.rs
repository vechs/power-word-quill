//! Review Queue and is:flagged must use the same evidence, scope and decisions.
use super::*;
use store::pages::PAGE_SIZE;

pub(super) struct Scan {
    library: Library,
    session: Option<Uuid>,
    speakers: Vec<String>,
    actors: Vec<String>,
    snapshot: Option<Transcript>,
}

impl Desktop {
    pub(super) fn review_scan(&self, session: Option<Uuid>) -> Option<Scan> {
        let data = self.transcript.as_ref()?;
        let snapshot = if data.pages.is_some() {
            // Share the immutable directory. Include the live tail, which may
            // not have reached SQLite yet, without copying the viewport cache.
            let mut snapshot = data.search_snapshot();
            snapshot.lines.clone_from(&data.lines);
            Some(snapshot)
        } else if self.live.is_some() || data.count() <= PAGE_SIZE {
            Some(data.clone())
        } else {
            // An archive opened by direct replay may be too big to clone on
            // the UI thread. Replay the requested scope in the worker instead.
            None
        };
        Some(Scan {
            library: self.library()?,
            session,
            speakers: self
                .current_campaign()
                .map(|c| c.channel_members.clone())
                .unwrap_or_default(),
            actors: self.review_actor_names(),
            snapshot,
        })
    }
}

impl Scan {
    pub(super) fn run(self, refs: &ReferenceLibrary) -> StorageResult<Vec<Finding>> {
        let entries = match self
            .snapshot
            .as_ref()
            .map(|data| entries(data, self.session))
        {
            Some(Ok(entries)) => entries,
            _ => {
                let data = match self.session {
                    Some(id) => self.library.load_session_view(id)?,
                    None => self.library.load_view()?,
                };
                entries(&data, self.session)?
            }
        };
        review::scan(
            &self.library.folder,
            &entries,
            &self.speakers,
            &self.actors,
            refs,
        )
    }
}

pub(super) fn entries(
    data: &Transcript,
    session: Option<Uuid>,
) -> StorageResult<Vec<review::Entry>> {
    let mut result = Vec::new();
    if let Some(pages) = &data.pages {
        let mut ids = data.display_indices(session).filter_map(|i| {
            let h = &pages.directory[i];
            (!h.foundry && !data.binned.contains(&h.id)).then_some(h.id)
        });
        loop {
            let batch: Vec<_> = ids.by_ref().take(PAGE_SIZE).collect();
            if batch.is_empty() {
                break;
            }
            let rows = pages.library.read_page(&batch, &data.revisions)?;
            result.extend(rows.iter().map(Line::review_entry));
        }
    }
    result.extend(
        data.display_rows(session)
            .filter(|line| line.foundry.is_none() && !data.binned.contains(&line.id))
            .map(Line::review_entry),
    );
    Ok(result)
}

use review::Issue;

pub(super) const FILTERS: [Option<Issue>; 7] = [
    None,
    Some(Issue::Confidence),
    Some(Issue::Speaker),
    Some(Issue::Actor),
    Some(Issue::Reference),
    Some(Issue::Overlap),
    Some(Issue::Wording),
];

pub(super) fn filter_name(filter: Option<Issue>) -> &'static str {
    match filter {
        None => tr("All issues"),
        Some(Issue::Confidence) => tr("Low transcription confidence"),
        Some(Issue::Speaker) => tr("Speaker"),
        Some(Issue::Actor) => tr("Actor"),
        Some(Issue::Reference) => tr("References"),
        Some(Issue::Overlap) => tr("Overlapping speech"),
        Some(Issue::Wording) => tr("Wording and spelling"),
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Order {
    #[default]
    Time,
    Lowest,
    Highest,
}

impl Order {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Time => tr("Oldest first"),
            Self::Lowest => tr("Lowest confidence first"),
            Self::Highest => tr("Highest confidence first"),
        }
    }
}

// Keep the list used by playback, paging, and Assistant approval identical to
// the one on screen. Hidden items retain their suggestions without rescanning.
impl ReviewQueue {
    pub(super) fn arrange(&mut self) {
        self.findings.append(&mut self.hidden);
        if let Some(filter) = self.filter {
            (self.findings, self.hidden) = std::mem::take(&mut self.findings)
                .into_iter()
                .partition(|finding| finding.issues.contains(&filter));
        }
        self.findings.sort_unstable_by(|a, b| {
            use std::cmp::Ordering::*;
            match (self.order, a.confidence, b.confidence) {
                (Order::Time, _, _) | (_, None, None) => Equal,
                (_, Some(_), None) => Less,
                (_, None, Some(_)) => Greater,
                (Order::Lowest, Some(x), Some(y)) => x.total_cmp(&y),
                (Order::Highest, Some(x), Some(y)) => y.total_cmp(&x),
            }
            .then_with(|| a.position.cmp(&b.position))
        });
        self.remaining = self.findings.iter().map(|f| f.review_seconds).sum();
    }
}

impl Desktop {
    pub(super) fn arrange_queue(&mut self, cx: &mut Context<Self>) {
        let Some(queue) = &mut self.review_queue else {
            return;
        };
        queue.arrange();
        queue.selected = None;
        self.review_scroll
            .reset_with_uniform_height(queue.findings.len(), px(96.));
        if let Some(first) = queue.findings.first().map(|f| f.id) {
            self.select_review(first, false, cx);
        } else {
            self.pause_playback();
        }
        cx.notify();
    }

    pub(super) fn review_filters(&self, queue: &ReviewQueue, cx: &Context<Self>) -> Div {
        let estimate = queue.remaining.div_ceil(60);
        let title = crate::i18n::tr_format!("About {} min left", [], estimate);
        let issue = picker_button("review-issue", filter_name(queue.filter));
        let order = picker_button("review-order", queue.order.name());
        let hint = tr(
            "Audio length plus five seconds per visible entry. Missing durations are estimated from word count.",
        );
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(self.picker(Menu::ReviewFilter, issue, cx))
            .child(self.picker(Menu::ReviewOrder, order, cx))
            .child(div().flex_1())
            .when(estimate > 0, |row| {
                row.child(
                    label(title)
                        .id("review-estimate")
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(hint.into())).into()),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_order_keeps_unknown_last_and_filter_restores_workload() {
        let findings = [None, Some(0.9), Some(0.4), Some(0.4)]
            .into_iter()
            .enumerate()
            .map(|(position, confidence)| Finding {
                id: Uuid::new_v4(),
                reasons: vec![],
                issues: if position >= 2 {
                    vec![Issue::Confidence]
                } else {
                    vec![Issue::Speaker]
                },
                confidence,
                position,
                review_seconds: 7,
                suggestion: None,
            })
            .collect();
        let mut queue = ReviewQueue {
            id: Uuid::new_v4(),
            session: None,
            findings,
            hidden: vec![],
            filter: None,
            order: Order::Lowest,
            remaining: 0,
            review_prompt: None,
            submitted: false,
            selected: None,
            loading: false,
        };
        let positions = |queue: &ReviewQueue| {
            queue
                .findings
                .iter()
                .map(|f| f.position)
                .collect::<Vec<_>>()
        };
        queue.arrange();
        assert_eq!(positions(&queue), [2, 3, 1, 0]);
        queue.filter = Some(Issue::Confidence);
        queue.arrange();
        assert_eq!(positions(&queue), [2, 3]);
        assert_eq!(queue.remaining, 14);
        queue.filter = None;
        queue.order = Order::Highest;
        queue.arrange();
        assert_eq!(positions(&queue), [1, 2, 3, 0]);
        queue.order = Order::Time;
        queue.arrange();
        assert_eq!(positions(&queue), [0, 1, 2, 3]);
        assert_eq!(queue.remaining, 28);
    }
}
