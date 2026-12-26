use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui::magic) enum Visitor {
    Raven,
    Bookworm,
    Mimic,
    Coins,
    Notes,
    Camp,
    Ward,
    Ink,
}

const RAVEN: &[&str] = &[
    "       #####    ",
    "      #vVvvv#   ",
    "     #vv##ww##  ",
    "     #vv##w#yy# ",
    "    #vVvv##ooo# ",
    "   #vVvvv###    ",
    "  #vVvvv##v#    ",
    " #vvv##v#v#     ",
    "#######v##      ",
    "     #y#y#      ",
];

const HATS: [&[&str]; 3] = [
    &["  vVV", "  #vvv", "  #yoo#", "#########"],
    &["    B ", " y  y  y", " yyyyyyy", "  yrBry "],
    &["   ###", "  #bbb#", "  #yyy#", "#########"],
];

const BOOK: &[&str] = &[
    "  #####   #####  ",
    " #wwwww# #wwwww# ",
    "#YwwYYww#wwYYwwY#",
    "#YwwwYww#wwYwwwY#",
    "#YwwYYww#wwYYwwY#",
    "#Ywwwwww#wwwwwwY#",
    "#rrrrrrr#rrrrrrr#",
    " ######rrr###### ",
];

fn mimic(w: &mut Window, center: Point<Pixels>, t: f32, scale: f32) {
    let bite = (t * 8.).sin().max(0.) * 2.;
    let origin = center + offset(-6.5 * scale, -4. * scale);
    sprite(
        w,
        origin,
        &[
            "  #########  ",
            " #rwwrrrwwr# ",
            " #rrwrwrwrr# ",
            " #oyyoyoyyo# ",
            " #yooyyyooy# ",
            " #yooy#yooy# ",
            " #yyyyyyyyy# ",
            "  #########  ",
        ],
        scale,
    );
    sprite(
        w,
        origin + offset(0., -(3. + bite) * scale),
        &[
            "  #########  ",
            " #yoooooooy# ",
            "#y##YY#YY##y#",
            "#yy#######yy#",
            " #ww#w#w#ww# ",
        ],
        scale,
    );
}

fn coins(w: &mut Window, at: Point<Pixels>, t: f32) {
    // Project a spinning coin onto the caption plane and bounce in short,
    // successively smaller arcs. Face width stays positive even edge-on.
    for i in -2..=2 {
        let x = i as f32;
        let age = (t - 0.15 * (x + 2.)).max(0.);
        let u = (age / 0.82).fract();
        let bounce = 4. * u * (1. - u) * 0.6_f32.powi((age / 0.82) as i32);
        let spin = (age * 5. * (1. + x / 12.)).cos();
        let width = 1. + 5. * spin.abs();
        let center = at + offset(x * 19., 7. - 15. * bounce);
        // A stack of horizontal strips keeps the graphic pixel sharp.
        for y in -3..=3 {
            let edge = width * (1. - (y as f32 / 3.5).powi(2)).sqrt();
            let ink = match y {
                -3 => 0xfff1a3,
                2 | 3 => 0xca7330,
                _ => 0xffc75c,
            };
            let strip = |half| {
                Bounds::centered_at(
                    center + offset(0., 2. * y as f32),
                    size(px(half * 2.), px(2.)),
                )
            };
            w.paint_quad(fill(strip(edge + 1.4), rgb(0x553047)));
            w.paint_quad(fill(strip(edge), rgb(ink)));
        }
        if width > 3.5 {
            sprite(w, center + offset(-2., -3.), &[".Y.", "YYY", ".Y."], 1.5);
        }
    }
}

fn notes(w: &mut Window, at: Point<Pixels>, t: f32) {
    let tune = [2., 0., 1., 3., 4., 3., 1., 0.];
    for line in -2..=2 {
        w.paint_quad(fill(
            Bounds::centered_at(at + offset(0., line as f32 * 4.), size(px(132.), px(1.))),
            color(MUTED).alpha(0.52),
        ));
    }
    for (i, pitch) in tune.into_iter().enumerate() {
        let beat = (2. * t - i as f32 - 0.4).abs();
        let jump = (1. - 2. * beat).max(0.);
        let position = at + offset((i as f32 - 3.5) * 16., 9. - pitch * 2. - 5. * jump);
        let ink = if jump > 0. {
            color(ACCENT)
        } else {
            color(TEXT)
        };
        circle(w, position, 2.8 + jump, ink);
        w.paint_quad(fill(
            Bounds::new(position + offset(1., -11.), size(px(1.8), px(11.))),
            ink,
        ));
    }
}

fn camp(w: &mut Window, at: Point<Pixels>, t: f32) {
    const PINE: &[&str] = &["..#..", ".#g#.", ".#G#.", "#gGG#", "##y##", "..o.."];
    let ground = at + offset(0., 12.);
    for (x, scale) in [(-54., 3.), (-43., 4.), (39., 2.5), (47., 4.)] {
        sprite(w, ground + offset(x, -6. * scale), PINE, scale);
    }
    sprite(
        w,
        ground + offset(-29., -22.),
        &[
            "     ##      ",
            "    #yy#     ",
            "   #yYry#    ",
            "  #yYYrro#   ",
            " #yYYYrroo#  ",
            "#yY#YYrrooo# ",
            "#y###Yrroooo#",
            "#############",
        ],
        2.75,
    );
    let fire = ground + offset(20., -4.);
    circle(w, fire, 12. + (7. * t).cos(), rgb(0xff8023).alpha(0.19));
    for i in 0..3 {
        let rise = (t * 1.5 + i as f32 / 3.).fract();
        let spark = fire + offset(3. * (t * 6. + i as f32).cos(), -21. * rise);
        circle(w, spark, 1.6 - rise, rgb(0xffb92d).alpha(1. - rise));
    }
    sprite(
        w,
        fire + offset(-7., -12.),
        &[
            "...o...", "..oyo..", ".oyyo.o", "oyYYyoo", "oyyYyyo", ".oYYYy.", "#######", "o##o##o",
        ],
        2.,
    );
}

// The inscription is a tiny fixed drawing. No application text, selection
// or scrolling state is read or changed by the parchment animation.
const MONOGRAM: &[&str] = &[
    "####..#...#..###.",
    "#...#.#...#.#...#",
    "####..#.#.#.#...#",
    "#.....#.#.#.#..##",
    "#......#.#...####",
];

fn scroll_width(t: f32) -> f32 {
    5. + 36. * (t.min(4. - t) / 0.6).clamp(0., 1.).powi(2)
}

fn parchment(w: &mut Window, at: Point<Pixels>, t: f32, ward: bool) {
    let half = scroll_width(t);
    let sheet = |height| Bounds::centered_at(at, size(px(half * 2.), px(height)));
    w.paint_quad(fill(sheet(21.), rgb(0x753c36)));
    w.paint_quad(fill(sheet(18.), rgb(0xffe0aa)));
    for dir in [-1., 1.] {
        let spindle = at + offset(dir * half, 0.);
        for (width, height, ink) in [
            (5., 29., 0x753c36),
            (8., 23., 0xd38842),
            (4., 23., 0xffeaaf),
        ] {
            w.paint_quad(fill(
                Bounds::centered_at(spindle, size(px(width), px(height))),
                rgb(ink),
            ));
        }
    }
    if half < 36. {
        return;
    }
    if ward {
        sprite(
            w,
            at + offset(-10., -11.),
            &[
                "##########",
                "#BBbbbbBB#",
                "#BbbwwbbB#",
                "#bbwwwwbb#",
                "#bwwBBwwb#",
                "#bbwwwwbb#",
                ".#bbwwbb#.",
                "..#bbbb#..",
                "...#bb#...",
                "....##....",
            ],
            2.2,
        );
        for dir in [-1., 1.] {
            let pulse = (t * 1.6).fract();
            let distance = 14. + 16. * pulse;
            for point in -3..=3 {
                let y = point as f32;
                circle(
                    w,
                    at + offset((distance - 0.5 * y * y) * dir, y * 2.),
                    1.4,
                    rgb(0x36549f).alpha(1. - pulse),
                );
            }
        }
    } else {
        let brush = (t - 0.8) * 22. - 26.;
        for (y, row) in MONOGRAM.iter().enumerate() {
            for (x, _) in row.bytes().enumerate().filter(|(_, cell)| *cell == b'#') {
                let x = x as f32 * 2.5 - 20.;
                let opacity =
                    ((brush - x) / 4.).clamp(0., 1.) * ((x + 29. - brush) / 12.).clamp(0., 1.);
                let pos = at + offset(x, y as f32 * 2.5 - 5.);
                w.paint_quad(fill(
                    Bounds::centered_at(pos, size(px(2.5), px(2.5))),
                    rgb(0x473163).alpha(opacity),
                ));
            }
        }
        if brush.abs() < 27. {
            sprite(
                w,
                at + offset(brush, -7.),
                &["....#V", "...#V#", "..#V#", ".#V#", ".##", "#"],
                1.8,
            );
        }
    }
}

impl Visitor {
    pub(super) fn paint(self, w: &mut Window, top: Point<Pixels>, t: f32, accessory: u8) {
        // Keep the scene in the empty centre of the caption. No hitboxes,
        // interactive overlays or window control geometry changes.
        let at = top + offset(0., titlebar::CAPTION_HEIGHT * 0.5);
        let travel = (t / 4. * PI).cos();
        match self {
            Self::Raven => {
                let hop = 3. * (t * 7.).sin().abs();
                let pos = at + offset(-12. - 48. * travel, -3. - hop);
                sprite(w, pos, RAVEN, 1.65);
                sprite(w, pos + offset(8., -5.), HATS[usize::from(accessory)], 1.65);
                for i in 1..=3 {
                    let drift = i as f32 * 9.;
                    circle(
                        w,
                        pos + offset(-drift, 9. + 3. * (t * 6. + drift).sin()),
                        1.6,
                        rgb(0xffcf5c),
                    );
                }
            }
            Self::Bookworm => {
                let pos = at + offset(-6. - travel * 6., -10. + 2. * (t * 5.).sin());
                sprite(
                    w,
                    pos,
                    &[
                        " ##### ", "#GGGGg#", "#w#Gw##", "#GGGGg#", " #g##g#", " #GGGg#",
                        " #gGGg#", " #GGGg#",
                    ],
                    1.8,
                );
                sprite(w, at + offset(-17., -2.), BOOK, 2.);
            }
            Self::Mimic => mimic(w, at + offset(travel * 40., -2.), t, 2.),
            Self::Coins => coins(w, at, t),
            Self::Notes => notes(w, at, t),
            Self::Camp => camp(w, at, t),
            Self::Ward | Self::Ink => parchment(w, at, t, self == Self::Ward),
        }
    }
}

impl Magic {
    pub(in crate::ui) fn bin_visitor(&self) -> Option<impl IntoElement> {
        let time = self.elapsed;
        (self.active == Some(Spell::Visit(Visitor::Mimic))).then(|| {
            canvas(
                |_, _, _| (),
                move |b, _, w, _| {
                    mimic(w, b.center() + offset(0., -1.), time, 1.45);
                },
            )
            .absolute()
            .inset_0()
            .size_full()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_unfurls_and_rewinds_inside_the_caption() {
        assert_eq!(scroll_width(0.), scroll_width(4.));
        for i in 0..=48 {
            let t = i as f32 / 12.;
            assert!((5. ..=41.).contains(&scroll_width(t)));
            assert!((scroll_width(t) - scroll_width(4. - t)).abs() < 0.001);
        }
        assert!(MONOGRAM.iter().all(|row| row.len() == 17));
    }
}
