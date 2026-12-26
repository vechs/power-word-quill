use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui::magic) enum Visitor {
    Raven,
    Bookworm,
    Mimic,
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
