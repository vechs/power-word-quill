use super::*;
use gpui::{Pixels, Point};
use quill_core::foundry::DieStyle;
use std::collections::VecDeque;

mod art;
use art::Visitor;
pub(super) mod die;
mod lettering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spell {
    Disco,
    Roll,
    Fireball,
    Wild,
    Arcade,
    Runes,
    Quill,
    Visit(Visitor),
    Aurora,
}

impl Spell {
    fn is_extra(self) -> bool {
        matches!(self, Self::Visit(_) | Self::Aurora)
    }
}

const KONAMI: &str = "↑↑↓↓←→←→ba";
const SPELLS: &[(&str, Spell)] = &[
    ("disco", Spell::Disco),
    ("roll", Spell::Roll),
    ("fireball", Spell::Fireball),
    ("wildmagic", Spell::Wild),
    (KONAMI, Spell::Arcade),
    ("runes", Spell::Runes),
    ("zzraven", Spell::Visit(Visitor::Raven)),
    ("zzbookworm", Spell::Visit(Visitor::Bookworm)),
    ("zzmimic", Spell::Visit(Visitor::Mimic)),
    ("zzcoins", Spell::Visit(Visitor::Coins)),
    ("zznotes", Spell::Visit(Visitor::Notes)),
    ("zzcamp", Spell::Visit(Visitor::Camp)),
    ("zzward", Spell::Visit(Visitor::Ward)),
    ("zzink", Spell::Visit(Visitor::Ink)),
    ("zzaurora", Spell::Aurora),
];

#[derive(Default)]
struct Sequence {
    prefix: String,
    last: Option<Instant>,
}

impl Sequence {
    // Keep only a matching prefix. Arrow codes are distinct from typed letters.
    fn advance(&mut self, key: &str, now: Instant, extras: bool) -> (Option<Spell>, bool) {
        if !extras && self.prefix.starts_with('z') {
            self.prefix.clear();
        }
        if self
            .last
            .replace(now)
            .is_none_or(|at| now.duration_since(at) > Duration::from_millis(1250))
        {
            self.prefix.clear();
        }
        let symbol = match key {
            "up" => '↑',
            "down" => '↓',
            "left" => '←',
            "right" => '→',
            _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => {
                key.as_bytes()[0].to_ascii_lowercase() as char
            }
            _ => {
                self.prefix.clear();
                return (None, false);
            }
        };
        if symbol == 'z' && !extras {
            self.prefix.clear();
            return (None, false);
        }
        self.prefix.push(symbol);
        while !SPELLS
            .iter()
            .any(|(word, _)| word.starts_with(&self.prefix))
        {
            self.prefix.remove(0);
        }
        if let Some((_, spell)) = SPELLS.iter().find(|(word, _)| *word == self.prefix) {
            self.prefix.clear();
            return (Some(*spell), true);
        }
        // Only reserve seek keys after the four-key lead-in.
        (
            None,
            self.prefix.starts_with("zz")
                || (self.prefix.starts_with("↑↑↓↓") && matches!(symbol, '←' | '→'))
                || (self.prefix.len() > 1 && matches!(symbol, 's' | 'e' | 'm' | 'a' | 'c')),
        )
    }
}

#[derive(Default)]
struct Streak {
    face: u8,
    repeats: u8,
    count: u8,
    last: Option<Instant>,
}

impl Streak {
    fn roll(&mut self, face: u8, now: Instant) -> bool {
        self.repeats = if self.face == face {
            self.repeats.saturating_add(1)
        } else {
            self.face = face;
            1
        };
        if self
            .last
            .replace(now)
            .is_none_or(|at| now.duration_since(at) > Duration::from_secs(4))
        {
            self.count = 0;
        }
        self.count += 1;
        if self.count == 5 {
            self.count = 0;
            return true;
        }
        false
    }
}

#[derive(Default)]
pub(super) struct Magic {
    sequence: Sequence,
    taps: u8,
    last_tap: Option<Instant>,
    streak: Streak,
    accessory: u8,
    // One bit for each visitor. Like the streak, the collection lives only
    // in this window. It never goes into preferences or campaign metadata.
    collection: u8,
    active: Option<Spell>,
    started: Option<Instant>,
    elapsed: f32,
    face: u8,
    foundry: bool,
    die_style: Option<DieStyle>,
    queued_faces: VecDeque<(u8, Option<DieStyle>)>,
    stolen: bool,
    reduced: bool,
    ink: VecDeque<(Point<Pixels>, Instant)>,
    timer: Option<Task<()>>,
}

impl Magic {
    fn tap(&mut self, now: Instant) -> bool {
        if self
            .last_tap
            .replace(now)
            .is_none_or(|at| now.duration_since(at) > Duration::from_millis(500))
        {
            self.taps = 0;
        }
        self.taps = self.taps.saturating_add(1);
        self.taps == 7 || self.active == Some(Spell::Quill)
    }

    fn clear(&mut self) {
        self.active = None;
        self.foundry = false;
        self.die_style = None;
        self.queued_faces.clear();
        self.started = None;
        self.elapsed = 0.;
        self.timer = None;
        self.ink.clear();
        self.taps = 0;
        self.sequence.prefix.clear();
    }

    // Playback of a received roll never rolls again or affects the local streak.
    pub(super) fn foundry_roll(&mut self, face: u8, style: Option<DieStyle>) {
        if !(1..=20).contains(&face) {
            return;
        }
        if self.foundry {
            // Keep bursts short. All faces remain available in the transcript.
            if self.queued_faces.len() < 8 {
                self.queued_faces.push_back((face, style));
            }
            return;
        }
        self.clear();
        self.active = Some(Spell::Roll);
        self.foundry = true;
        self.stolen = false;
        self.start_face(face, style);
    }

    fn start_face(&mut self, face: u8, style: Option<DieStyle>) {
        self.die_style = style;
        self.face = face;
        self.elapsed = 0.;
        self.started = Some(Instant::now());
        self.timer = None;
    }

    fn cast(&mut self, mut spell: Spell, now: Instant) {
        if self.foundry || (self.reduced && spell != Spell::Roll) {
            return;
        }
        if spell == Spell::Aurora && self.collection != u8::MAX {
            return;
        }
        if let Spell::Visit(visitor) = spell {
            self.collection |= 1 << visitor as u8;
            if visitor == Visitor::Raven {
                self.accessory = (self.accessory + 1) % 3;
            }
        }
        let previous = self.active;
        self.clear();
        if spell == Spell::Wild {
            let mut choices = [
                Spell::Disco,
                Spell::Roll,
                Spell::Fireball,
                Spell::Arcade,
                Spell::Runes,
                Spell::Quill,
            ];
            fastrand::shuffle(&mut choices);
            spell = if previous == Some(choices[0]) {
                choices[1]
            } else {
                choices[0]
            };
        } else if previous == Some(spell)
            && !matches!(spell, Spell::Roll | Spell::Fireball | Spell::Visit(_))
        {
            return;
        }
        if spell == Spell::Roll {
            self.local_roll(fastrand::u8(1..=20), now);
        }
        self.active = Some(spell);
        self.started = Some(now);
    }

    // Only the local die earns streaks. This is deliberately separate from
    // start_face, which handles both single and queued remote results.
    fn local_roll(&mut self, face: u8, now: Instant) {
        self.face = face;
        if self.reduced {
            self.streak = Streak::default();
            self.stolen = false;
            return;
        }
        self.stolen = self.streak.roll(face, now);
        if self.triple() {
            self.collection = u8::MAX;
        }
    }

    fn triple(&self) -> bool {
        !self.foundry && !self.reduced && self.streak.repeats == 3
    }

    fn motion(&mut self, reduced: bool) {
        if self.reduced == reduced {
            return;
        }
        self.reduced = reduced;
        if reduced {
            self.streak = Streak::default();
            self.stolen = false;
            if self.active != Some(Spell::Roll) {
                self.clear();
            }
        }
        // A change can replace an animation deadline with a single expiry.
        self.timer = None;
    }

    pub(super) fn reset_input(&mut self) {
        self.sequence.prefix.clear();
    }

    pub(super) fn pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Desktop>) {
        if self.active == Some(Spell::Quill) {
            if !self.reduced {
                if self.ink.len() >= 48 {
                    self.ink.pop_front();
                }
                self.ink.push_back((position, Instant::now()));
            }
            cx.notify();
        }
    }

    pub(super) fn frame(&mut self, window: &Window, cx: &Context<Desktop>) {
        self.motion(cx.reduce_motion());
        let Some(start) = self.started else { return };
        self.elapsed = start.elapsed().as_secs_f32();
        let duration = match self.active {
            Some(Spell::Visit(_)) => 4.,
            Some(Spell::Fireball) => 3.5,
            Some(Spell::Roll) if self.foundry => 1.65,
            Some(Spell::Roll) if self.stolen => 5.0,
            Some(Spell::Roll) => 3.5,
            _ => f32::INFINITY,
        };
        if self.elapsed >= duration {
            if let Some((next, style)) = self.queued_faces.pop_front() {
                self.start_face(next, style);
            } else {
                self.clear();
                return;
            }
        }
        while self
            .ink
            .front()
            .is_some_and(|(_, t)| t.elapsed().as_millis() > 420)
        {
            self.ink.pop_front();
        }
        if self.timer.is_some() {
            return;
        }
        let moving_until = match self.active {
            Some(Spell::Roll) if !self.stolen && self.triple() => 2.7,
            Some(Spell::Roll) if !self.stolen => match self.face {
                1 => 1.22,
                20 => 2.7,
                _ => 0.72,
            },
            _ => duration,
        };
        let delay = match self.active {
            Some(Spell::Visit(_)) => (duration - self.elapsed).min(1. / 12.),
            Some(Spell::Disco) if !self.reduced && window.is_window_active() => 0.05,
            Some(Spell::Quill) if !self.ink.is_empty() => 0.033,
            _ if !duration.is_finite() => return,
            _ if self.reduced || self.elapsed >= moving_until => duration - self.elapsed,
            _ => 0.033,
        };
        self.timer = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f32(delay))
                .await;
            let _ = view.update(cx, |v, cx| {
                v.magic.timer = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn palette(&self, base: palette::Palette, light: bool) -> palette::Palette {
        match self.active {
            Some(Spell::Disco) => base.disco(self.elapsed * 0.14, light),
            Some(Spell::Arcade) => palette::Palette::arcade(light),
            Some(Spell::Aurora | Spell::Visit(_)) if self.collection == u8::MAX => {
                palette::Palette::aurora(light)
            }
            _ => base,
        }
    }
}

impl Desktop {
    fn extra_context(&self, window: &Window, cx: &Context<Self>) -> bool {
        !cx.reduce_motion()
            && window.is_window_active()
            && self.focus.is_focused(window)
            && self.live.is_none()
            && self.dialog.is_none()
            && self.menu.is_none()
            && self.review_queue.is_none()
            && self.highlight_menu.is_none()
            && !self.selection.active()
            && !self.searching_campaign()
            && !self.playback.as_ref().is_some_and(|p| p.wave.editing())
            && !window
                .context_stack()
                .iter()
                .any(|k| k.contains("Input") || k.contains("PickerTrigger"))
    }

    pub(super) fn magic_frame(&mut self, window: &Window, cx: &Context<Self>) {
        if (self.magic.sequence.prefix.starts_with('z')
            || self.magic.active.is_some_and(Spell::is_extra))
            && !self.extra_context(window, cx)
        {
            self.magic.reset_input();
            if self.magic.active.is_some_and(Spell::is_extra) {
                self.magic.clear();
            }
        }
        self.magic.frame(window, cx);
    }

    pub(super) fn magic_key(
        &mut self,
        event: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        let modal = self.menu.is_some()
            || self.dialog.is_some()
            || self.review_queue.is_some()
            || self.highlight_menu.is_some()
            || self.selection.active();
        if !modal
            && key.key == "escape"
            && self.magic.active.is_some()
            && !window.context_stack().iter().any(|k| k.contains("Input"))
        {
            self.magic.clear();
            cx.notify();
            return true;
        }
        let m = key.modifiers;
        let shifted_letter =
            m.shift && key.key.len() == 1 && key.key.as_bytes()[0].is_ascii_alphabetic();
        if modal
            || !self.focus.is_focused(window)
            || event.is_held
            || m.control
            || m.platform
            || m.function
            || m.alt
            || (m.shift && !shifted_letter)
        {
            self.magic.reset_input();
            return false;
        }
        let now = Instant::now();
        let extras = (key.key.eq_ignore_ascii_case("z")
            || self.magic.sequence.prefix.starts_with('z'))
            && !self.magic.foundry
            && self.extra_context(window, cx)
            && !self
                .settings
                .hotkeys
                .values()
                .any(|keys| keys.split_whitespace().any(|key| key == "z"));
        let (spell, consumed) = self.magic.sequence.advance(&key.key, now, extras);
        if let Some(spell) = spell {
            self.magic.cast(spell, now);
            cx.notify();
        }
        consumed
    }

    pub(super) fn emblem(&self, cx: &Context<Self>) -> Stateful<Div> {
        self.magic.logo().id("emblem").on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _, window, cx| {
                cx.stop_propagation();
                if v.dialog.is_none() && v.review_queue.is_none() && v.menu.is_none() {
                    window.focus(&v.focus, cx);
                    let now = Instant::now();
                    if v.magic.tap(now) {
                        v.magic.cast(Spell::Quill, now);
                        cx.notify();
                    }
                }
            }),
        )
    }
}

// Keep the native preference even when a user toggles the local override.
thread_local! {
    static SYSTEM_MOTION_REDUCED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub(super) fn configure_motion(reduce: bool, cx: &mut gpui::App) {
    cx.set_reduce_motion(reduce || SYSTEM_MOTION_REDUCED.get());
}

// The platform preference is read at launch. GPUI also honours it for its
// own transitions, and tests can set the same flag without a desktop session.
pub(crate) fn init_motion(
    #[cfg(target_os = "linux")] cx: &gpui::App,
    #[cfg(not(target_os = "linux"))] cx: &mut gpui::App,
) {
    #[cfg(target_os = "macos")]
    cx.set_reduce_motion(
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion(),
    );
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut enabled = 1i32;
        #[expect(unsafe_code)]
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one Win32 BOOL into
        // this live, aligned i32 and does not retain its address.
        if unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(std::ptr::addr_of_mut!(enabled).cast()),
                Default::default(),
            )
        }
        .is_ok()
        {
            cx.set_reduce_motion(enabled == 0);
        }
    }
    #[cfg(target_os = "linux")]
    cx.spawn(async move |cx| {
        use ashpd::desktop::settings::{ReducedMotion, Settings};
        if let Ok(portal) = Settings::new().await
            && matches!(
                portal.reduced_motion().await,
                Ok(ReducedMotion::ReducedMotion)
            )
        {
            cx.update(|cx| {
                SYSTEM_MOTION_REDUCED.set(true);
                cx.set_reduce_motion(true);
            });
        }
    })
    .detach();
    SYSTEM_MOTION_REDUCED.set(cx.reduce_motion());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_sequence_requires_real_arrows_and_protects_playback() {
        let now = Instant::now();
        let mut seq = Sequence::default();
        for wrong in ["konami code", "uuddlrlrba", "↑↑↓↓←→←→ba", "^^!!<><>ba"] {
            for c in wrong.chars() {
                assert_eq!(seq.advance(&c.to_string(), now, true), (None, false));
            }
        }
        for key in [
            "left", "right", "up", "up", "down", "left", "up", "up", "down", "down",
        ] {
            assert_eq!(seq.advance(key, now, true), (None, false));
        }
        for key in ["left", "right", "left", "right"] {
            assert_eq!(seq.advance(key, now, true), (None, true));
        }
        assert_eq!(seq.advance("B", now, true), (None, false));
        assert_eq!(seq.advance("A", now, true), (Some(Spell::Arcade), true));
        assert_eq!(seq.advance("left", now, true), (None, false));
    }

    #[test]
    fn extras_require_the_whole_prefix_and_never_steal_a_real_roll() {
        let now = Instant::now();
        for &(word, spell) in SPELLS.iter().filter(|(word, _)| word.starts_with("zz")) {
            let mut seq = Sequence::default();
            for ch in word.chars() {
                assert_eq!(seq.advance(&ch.to_string(), now, false), (None, false));
            }
            for (i, ch) in word.chars().enumerate() {
                let (matched, consumed) = seq.advance(&ch.to_string(), now, true);
                assert_eq!(consumed, i > 0);
                assert_eq!(matched, (i + 1 == word.len()).then_some(spell));
            }
            let mut state = Magic {
                reduced: true,
                ..Magic::default()
            };
            state.cast(spell, now);
            assert!(state.active.is_none());
            state.reduced = false;
            state.foundry_roll(12, None);
            state.foundry_roll(6, None);
            state.cast(spell, now);
            assert!(state.foundry);
            assert_eq!(state.face, 12);
            assert_eq!(state.queued_faces, [(6, None)]);
        }
    }

    #[test]
    fn input_cannot_span_a_focus_change_or_timeout() {
        let mut state = Magic::default();
        let now = Instant::now();
        for key in ["d", "i", "s"] {
            state.sequence.advance(key, now, true);
        }
        state.reset_input();
        for key in ["c", "o", "r", "o"] {
            assert_eq!(state.sequence.advance(key, now, true).0, None);
        }
        for _ in 0..2 {
            assert_eq!(
                state
                    .sequence
                    .advance("l", now + Duration::from_secs(2), true)
                    .0,
                None
            );
        }
        for &(word, spell) in SPELLS {
            if spell == Spell::Arcade {
                continue;
            }
            let mut seq = Sequence::default();
            let result = word
                .chars()
                .filter_map(|key| seq.advance(&key.to_string(), now, true).0)
                .collect::<Vec<_>>();
            assert_eq!(result, [spell]);
        }
    }

    #[test]
    fn foundry_rolls_replay_the_kept_faces_independently_of_local_rolls() {
        let mut effect = Magic::default();
        for n in [0, 43] {
            effect.foundry_roll(n, None);
            assert_eq!(effect.active, None);
        }
        let style = Some(DieStyle {
            body: 0x112233,
            label: None,
            edge: None,
        });
        effect.foundry_roll(13, style);
        effect.foundry_roll(1, None);
        effect.foundry_roll(20, style);
        assert_eq!(effect.die_style, style);
        assert_eq!(effect.active, Some(Spell::Roll));
        assert_eq!(effect.face, 13);
        assert_eq!(effect.queued_faces, [(1, None), (20, style)]);
        assert!(!effect.stolen);
        assert_eq!(effect.streak.repeats, 0);
        effect.clear();
        assert!(effect.queued_faces.is_empty());
        assert!(effect.die_style.is_none());
        assert!(!effect.foundry);
    }

    #[test]
    fn repeated_rolls_count_goblins_and_natural_ones_separately() {
        let now = Instant::now();
        let mut streak = Streak::default();
        for face in [1, 1, 1] {
            assert!(!streak.roll(face, now));
        }
        assert_eq!((streak.face, streak.repeats), (1, 3));
        assert!(!streak.roll(20, now));
        assert_eq!((streak.face, streak.repeats), (20, 1));
        assert!(streak.roll(7, now));
        for _ in 0..4 {
            assert!(!streak.roll(2, now));
        }
        assert!(!streak.roll(7, now + Duration::from_secs(5)));
    }

    #[test]
    fn rare_triples_use_only_local_samples_and_preserve_queued_results() {
        let now = Instant::now();
        let mut m = Magic::default();
        for face in [1, 8, 20] {
            for n in 1..=4 {
                m.local_roll(face, now);
                assert_eq!(m.face, face);
                assert_eq!(m.triple(), n == 3);
                if n == 3 {
                    m.foundry_roll(face, None);
                    m.foundry_roll(19, None);
                    m.cast(Spell::Roll, now);
                    assert!(!m.triple());
                    assert!(m.foundry);
                    assert_eq!(m.face, face);
                    assert_eq!(m.queued_faces, [(19, None)]);
                    assert_eq!(m.streak.repeats, 3);
                    m.clear();
                }
            }
        }
    }

    #[test]
    fn reduced_motion_cancels_cosmetics_but_retains_static_die_results() {
        let now = Instant::now();
        let mut m = Magic::default();
        for &(_, spell) in SPELLS {
            if spell == Spell::Roll {
                continue;
            }
            m.motion(false);
            m.cast(spell, now);
            m.motion(true);
            m.cast(spell, now);
            assert!(matches!(m.active, None | Some(Spell::Roll)));
            assert!(m.timer.is_none());
            m.clear();
        }
        m.cast(Spell::Roll, now);
        assert!((1..=20).contains(&m.face));
        assert_eq!(m.streak.repeats, 0);
        m.motion(false);
        m.foundry_roll(12, None);
        m.foundry_roll(20, None);
        m.motion(true);
        assert_eq!(m.face, 12);
        assert_eq!(m.queued_faces, [(20, None)]);
        assert!(m.foundry && !m.stolen && !m.triple());
    }

    #[test]
    fn collection_and_local_streak_unlock_only_a_temporary_palette() {
        let now = Instant::now();
        let mut m = Magic::default();
        m.cast(Spell::Aurora, now);
        assert_eq!(m.active, None);
        for _ in 0..12 {
            m.cast(Spell::Visit(Visitor::Raven), now);
            m.foundry_roll(20, None);
            m.clear();
        }
        assert_ne!(m.collection, u8::MAX);
        for &(_, spell) in SPELLS {
            if matches!(spell, Spell::Visit(_)) {
                m.cast(spell, now);
            }
        }
        assert_eq!(m.collection, u8::MAX);
        for light in [true, false] {
            let base = palette::themes()[0].palette(light);
            m.clear();
            assert_eq!(m.palette(base, light), base);
            m.cast(Spell::Aurora, now);
            let overlay = m.palette(base, light);
            assert_ne!(overlay, base);
            for surface in [
                overlay.paper,
                overlay.sidebar,
                overlay.panel,
                overlay.selected,
                overlay.border,
            ] {
                for ink in [
                    overlay.text,
                    overlay.muted,
                    overlay.accent,
                    overlay.secondary,
                    overlay.danger,
                ] {
                    assert!(palette::contrast(surface, ink) >= 4.5);
                }
            }
            m.motion(true);
            m.cast(Spell::Aurora, now);
            assert_eq!(m.palette(base, light), base);
            m.motion(false);
            m.cast(Spell::Aurora, now);
            m.cast(Spell::Aurora, now);
            assert_eq!(m.palette(base, light), base);
        }
        let mut lucky = Magic::default();
        for _ in 0..3 {
            lucky.local_roll(9, now);
        }
        lucky.cast(Spell::Aurora, now);
        assert_eq!(lucky.active, Some(Spell::Aurora));
        assert_eq!(Magic::default().collection, 0);
    }

    #[test]
    fn seven_rapid_clicks_detach_and_one_returns_the_quill() {
        let mut magic = Magic::default();
        let now = Instant::now();
        for _ in 0..6 {
            assert!(!magic.tap(now));
        }
        let later = now + Duration::from_secs(1);
        for _ in 0..6 {
            assert!(!magic.tap(later));
        }
        assert!(magic.tap(later));
        magic.cast(Spell::Quill, later);
        assert_eq!(magic.active, Some(Spell::Quill));
        assert!(magic.tap(later));
        magic.cast(Spell::Quill, later);
        assert_eq!(magic.active, None);
    }

    #[test]
    fn temporary_colours_restore_the_exact_original_palette() {
        let mut magic = Magic::default();
        for light in [true, false] {
            for spell in [Spell::Disco, Spell::Arcade] {
                let base = palette::themes()[0].palette(light);
                magic.cast(spell, Instant::now());
                let start = magic.palette(base, light);
                assert_ne!(start, base);
                magic.elapsed = 2.;
                if spell == Spell::Disco {
                    assert_ne!(magic.palette(base, light), start);
                }
                magic.cast(spell, Instant::now());
                assert_eq!(magic.palette(base, light), base);
            }
        }
    }
}
