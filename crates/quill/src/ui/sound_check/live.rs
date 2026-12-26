//! Hold peaks only while Sound Check is visible. No separate audio subscriptions.
use super::*;

#[derive(Default)]
pub(super) struct Readings {
    highest: [Option<f32>; 2],
    raw: [Option<f32>; 4],
    raw_highest: [Option<f32>; 4],
    last: [Option<Instant>; 2],
    missing: [u64; 2],
}

impl Readings {
    pub(super) fn observe_array(&mut self, raw: [Option<f32>; 4]) -> bool {
        let changed = self.raw != raw;
        self.raw = raw;
        for (held, level) in self.raw_highest.iter_mut().zip(raw) {
            if let Some(peak) = level {
                *held = Some(held.unwrap_or_default().max(peak));
            }
        }
        changed
    }

    pub(super) fn observe(&mut self, levels: [Option<f32>; 2], now: Instant) -> bool {
        let previous = (self.highest, self.missing);
        for (input, level) in levels.into_iter().enumerate() {
            if let Some(peak) = level {
                self.highest[input] = Some(self.highest[input].unwrap_or_default().max(peak));
                self.last[input] = Some(now);
            }
            let last = self.last[input].get_or_insert(now);
            self.missing[input] = now.saturating_duration_since(*last).as_secs();
        }
        previous != (self.highest, self.missing)
    }
}

impl Panel {
    pub(super) fn live_meter(&self, name: &'static str, input: usize) -> Div {
        let level = self.levels[input];
        let highest = self.live.highest[input];
        let seconds = self.live.missing[input];
        let active = if seconds > 0 {
            crate::i18n::tr_format!("No buffers for {seconds} s", [seconds])
        } else if level.is_none() {
            "—".to_owned()
        } else if self.voiced[input] {
            tr("Voice detected").to_owned()
        } else {
            tr("Quiet").to_owned()
        };
        let near_limit = highest.is_some_and(|peak| peak >= 0.999);
        let peak = level_text(highest);
        let summary = if near_limit {
            crate::i18n::tr_format!(
                "Highest peak · {peak} · Check the input level for clipping.",
                [peak]
            )
        } else {
            crate::i18n::tr_format!("Highest peak · {peak}", [peak])
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(meter(name, level).flex_1())
                    .child(label(active).w(px(145.)).whitespace_normal()),
            )
            .child(
                label(summary)
                    .whitespace_normal()
                    .when(near_limit, |d| d.text_color(color(DANGER))),
            )
    }

    pub(super) fn array_meters(&self) -> Div {
        let mut group = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label(tr("Raw array inputs before steering")));
        for (index, channel) in ["USB 3", "USB 4", "USB 5", "USB 6"].into_iter().enumerate() {
            let held = self.live.raw_highest[index];
            let peak = level_text(held);
            let warning = held.is_some_and(|p| p >= 0.999);
            group = group.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(meter(channel, self.live.raw[index]).flex_1())
                    .child(
                        label(crate::i18n::tr_format!("Highest peak · {peak}", [peak]))
                            .w(px(205.))
                            .whitespace_normal()
                            .when(warning, |l| l.text_color(color(DANGER))),
                    ),
            );
        }
        if self.live.raw_highest.iter().flatten().any(|&p| p >= 0.999) {
            group = group.child(
                label(tr(
                    "Peak reached full scale. Lower the input level and test again.",
                ))
                .whitespace_normal(),
            );
        }
        group
    }

    pub(super) fn reset_peaks_button(&self, cx: &Context<Desktop>) -> Div {
        let id = self.id;
        div().flex().child(
            button("reset-sound-check-peaks", tr("Reset peaks")).on_click(cx.listener(
                move |view, _, _, cx| {
                    if let Some(p) = panel(&mut view.dialog, id)
                        && p.recording.is_some()
                    {
                        // Exclude any frames queued before the reset. Keep the gap clock.
                        p.live.observe(p.meters.read(), Instant::now());
                        p.meters.read_gate();
                        if let Some(array) = &p.array {
                            array.read();
                            p.live.raw = [None; 4];
                            p.live.raw_highest = [None; 4];
                        }
                        p.live.highest = [None; 2];
                        p.levels = [None; 2];
                        p.voiced = [false; 2];
                        cx.notify();
                    }
                },
            )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_peaks_are_separate_from_the_steered_microphone() {
        let mut readings = Readings::default();
        assert!(readings.observe_array([Some(0.5), Some(0.), Some(1.), Some(0.2)]));
        assert!(readings.observe_array([Some(0.1), Some(0.7), Some(0.5), None]));
        assert_eq!(
            readings.raw_highest,
            [Some(0.5), Some(0.7), Some(1.), Some(0.2)]
        );
        assert_eq!(readings.highest, [None; 2]);
        assert!(readings.observe_array([None; 4]));
        assert!(!readings.observe_array([None; 4]));
    }

    #[test]
    fn held_peaks_are_independent_and_silent_buffers_end_the_gap_clock() {
        let mut seen = Readings::default();
        let start = Instant::now();
        assert!(seen.observe([Some(1.), None], start));
        assert!(seen.observe([Some(0.), Some(0.5)], start + Duration::from_secs(3)));
        assert_eq!(seen.highest, [Some(1.), Some(0.5)]);
        assert_eq!(seen.missing, [0, 0]);
        assert!(seen.observe([None, Some(0.)], start + Duration::from_secs(5)));
        assert_eq!(seen.missing, [2, 0]);
        assert_eq!(seen.highest, [Some(1.), Some(0.5)]);
        seen.highest = [None; 2];
        assert!(!seen.observe([None; 2], start + Duration::from_millis(5200)));
        assert_eq!(seen.missing, [2, 0]);
        assert!(seen.observe([Some(0.), None], start + Duration::from_secs(7)));
        assert_eq!(seen.missing, [0, 2]);
        assert_eq!(seen.highest, [Some(0.), None]);
        assert_eq!(level_text(seen.highest[0]), "−∞ dBFS");
        assert_eq!(level_text(seen.highest[1]), "—");
    }
}
