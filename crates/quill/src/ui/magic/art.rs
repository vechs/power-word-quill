use super::*;
mod visitors;
use gpui::{Bounds, Rgba, Transformation, canvas, fill, point, quad, size, turns};
use std::f32::consts::{PI, TAU};
use titlebar::MARK_SIZE;
pub(super) use visitors::Visitor;

fn circle(window: &mut Window, center: Point<Pixels>, r: f32, ink: Rgba) {
    window.paint_quad(quad(
        Bounds::centered_at(center, size(px(2. * r), px(2. * r))),
        px(r),
        ink,
        px(0.),
        gpui::transparent_black(),
        Default::default(),
    ));
}

fn offset(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

fn sparks(window: &mut Window, origin: Point<Pixels>, t: f32, fire: bool) {
    let colors = if fire {
        [0xff6726, 0xffb326, 0xffe49c]
    } else {
        [0xffdb69, 0xfff4c2, 0xf09025]
    };
    for i in 0..54 {
        let lifetime = 0.9 + (i % 7) as f32 * 0.17;
        let age = t / lifetime;
        if !(0.0..1.0).contains(&age) {
            continue;
        }
        let a = i as f32 * 2.4;
        let distance = (80. + (i % 9) as f32 * 23.) * (1. - (1. - age).powi(3));
        let p = origin + offset(a.cos() * distance, a.sin() * distance + t * t * 85.);
        let c = rgb(colors[i % 3]).alpha(1. - age);
        if fire {
            circle(window, p, 1. + (1. - age) * 3., c);
        } else {
            let w = 2. + (a + t * 7.).sin().abs() * 5.;
            window.paint_quad(fill(Bounds::centered_at(p, size(px(w), px(4.))), c));
            if i % 4 == 0 {
                window.paint_quad(fill(Bounds::centered_at(p, size(px(2.), px(10.))), c));
            }
        }
    }
}

fn fireball(window: &mut Window, bounds: Bounds<Pixels>, elapsed: f32) {
    let impact = bounds.center();
    let t = elapsed - 0.65;
    if t < 0. {
        for i in (0..18).rev() {
            let u = ((elapsed - i as f32 * 0.012) / 0.65).max(0.);
            let pos = impact
                + offset(
                    -f32::from(bounds.size.width) * 0.47 * (1. - u),
                    -125. * (PI * u).sin(),
                );
            let r = 22. - i as f32;
            circle(window, pos, r * 1.6, rgb(0xff6022).alpha(0.14));
            circle(window, pos, r, rgb(0xff8624));
            circle(window, pos, r * 0.67, rgb(0xffec86));
        }
        return;
    }
    let fade = (2.85 - t).min(1.);
    for i in 0..26 {
        let a = i as f32 * TAU / 26.;
        let pos = impact + offset(a.cos() * 50., a.sin() * 45.);
        circle(
            window,
            pos,
            14. + (a * 7.).cos() * 10.,
            rgb(0x260e0d).alpha(0.24 * fade),
        );
        circle(window, pos, 2., rgb(0xff8138).alpha(0.8 * fade));
    }
    if t < 0.48 {
        let u = t / 0.48;
        circle(
            window,
            impact,
            90. * u,
            rgb(0xff7222).alpha(0.75 * (1. - u)),
        );
        circle(window, impact, 55. * u, rgb(0xffedaa).alpha(1. - u));
    }
    sparks(window, impact, t, true);
}

fn sprite(window: &mut Window, origin: Point<Pixels>, rows: &[&str], scale: f32) {
    for (y, row) in rows.iter().enumerate() {
        for (x, b) in row.bytes().enumerate() {
            let c = match b {
                b'v' => 0x7763a9,
                b'V' => 0xc5a7fa,
                b'o' => 0xc85c32,
                b'Y' => 0xfff49b,
                b'#' => 0x18152d,
                b'g' => 0x77bc49,
                b'G' => 0xc6ef78,
                b'r' => 0xff4664,
                b'y' => 0xffd151,
                b'b' => 0x288dbd,
                b'B' => 0x6bf5ee,
                b'w' => 0xfffae6,
                _ => continue,
            };
            let start = origin + offset(x as f32 * scale, y as f32 * scale);
            window.paint_quad(fill(Bounds::new(start, size(px(scale), px(scale))), rgb(c)));
        }
    }
}

const GOBLIN: &[&str] = &[
    "     #####     ",
    "    #GGGGg#    ",
    "## #GGGGggg# ##",
    "#g##gGGGggg##g#",
    " #gg##ggg##gg# ",
    "  #gyygggyyg#  ",
    "   #ggggggg#   ",
    "    #w###w#    ",
    "   #grrrrrg#   ",
    "  #g#bbybb#g#  ",
    "  ##bbbbbbb##  ",
    "    #######    ",
];

impl Magic {
    pub(in crate::ui) fn logo(&self) -> Div {
        let base = || div().flex_none().relative().size(px(MARK_SIZE));
        let layer = |name, tint| glyph(name, MARK_SIZE, tint).absolute().inset_0();
        let t = self.elapsed;
        match self.active {
            Some(Spell::Arcade) => base().child(
                canvas(
                    |_, _, _| (),
                    |bounds, _, w, _| {
                        sprite(
                            w,
                            bounds.origin + offset(1., 1.),
                            &[
                                "      y   www",
                                "     yyy wwwB",
                                "   yy y BwBB ",
                                "  yyyy BBwB  ",
                                "yy  y BBwB yy",
                                " yyy BBwB yy ",
                                " y yBBwB  yy ",
                                " yyBwBB y yy ",
                                " yBwBB yyyyy ",
                                " ByB yy y yy ",
                                " B yyyyyyyy  ",
                                "B   yyyyy    ",
                                "      y      ",
                            ],
                            3.,
                        );
                    },
                )
                .size_full(),
            ),
            Some(Spell::Disco) if !self.reduced => {
                let pose = Transformation::rotate(turns(0.036 * (t * 4.).sin()))
                    .with_translation(offset(0., -2.5 * (t * 4.).cos()));
                base()
                    .child(layer("die.svg", DIE).with_transformation(pose))
                    .child(layer("quill.svg", QUILL).with_transformation(pose))
            }
            Some(Spell::Quill) => base().child(layer("d20.svg", DIE)),
            Some(Spell::Roll) => {
                let u = if self.reduced { 1. } else { (t / 0.72).min(1.) };
                let landed = u >= 1.;
                let failed = landed && self.face == 1;
                let critical = landed && self.face == 20;
                let travel = if self.stolen && !self.reduced {
                    ((t - 1.1) / 2.9).clamp(0., 1.)
                } else {
                    0.
                };
                // Carry the die along the empty part of the caption. The original
                // hitbox stays put, even while the sprite is away.
                let carrying = self.stolen && (self.reduced || travel > 0. && travel < 1.);
                let (x, y, scale) = if carrying {
                    let stride = if self.reduced {
                        0.
                    } else {
                        (PI * travel).sin().powi(2)
                    };
                    (108. + stride * 108., -48., 0.35)
                } else {
                    (0., -7. * (PI * u).sin(), 1.)
                };
                let face = self.face;
                let turn = (1. - u).powi(2) * (1.3 + f32::from(face) * 0.025);
                let tone = if critical {
                    rgb(0xffd85f)
                } else if failed {
                    rgb(0xff8879)
                } else {
                    color(ACCENT)
                };
                let label = if critical || failed {
                    rgb(0x241328)
                } else {
                    color(BACKGROUND)
                };
                let colours = die::Colours::new(self.die_style, tone, label);
                let center = offset(x, y - 3. * scale);
                let mut mark = base().child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, _| {
                            die::paint(w, b.center() + center, 30. * scale, turn, colours);
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                );
                if landed && !carrying {
                    mark = mark.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .pb(px(7.))
                            .text_size(px(if face < 10 { 16. } else { 13. }))
                            .line_height(px(17.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(colours.label)
                            .child(face.to_string()),
                    );
                }
                if failed && !self.reduced {
                    let fall = ((t - 0.72) * 2.).clamp(0., 1.);
                    mark = mark
                        .child(
                            layer("crack.svg", BACKGROUND).with_transformation(
                                Transformation::translate(center)
                                    .with_scaling(size(scale * 1.42, scale * 1.42)),
                            ),
                        )
                        .child(
                            layer("quill.svg", QUILL).with_transformation(
                                Transformation::rotate(turns(0.13 * fall))
                                    .with_translation(offset(0., fall * fall * 65.))
                                    .with_alpha(1. - fall),
                            ),
                        );
                }
                if carrying {
                    let hop = if self.reduced {
                        0.
                    } else {
                        (t * 12.).sin() * 2.
                    };
                    mark = mark.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, w, _| {
                                let feet = bounds.origin + offset(x + 11., y + 28.);
                                sprite(w, feet, GOBLIN, 1.25);
                                sprite(w, feet + offset(5., 15. + hop), &["###"], 1.25);
                                sprite(w, feet + offset(10., 15. - hop), &["###"], 1.25);
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    );
                }
                mark
            }
            _ => theme::brand_mark(MARK_SIZE),
        }
    }

    pub(in crate::ui) fn raven(&self) -> Div {
        div()
            .relative()
            .size(px(48.))
            .flex_none()
            .child(gpui::img("raven.png").size_full())
            .when(self.active == Some(Spell::Disco), |d| {
                d.child(
                    glyph("shades.svg", 48., TEXT)
                        .absolute()
                        .inset_0()
                        .text_color(rgb(0x0a061e)),
                )
            })
    }

    pub(in crate::ui) fn overlay(&self, window: &Window) -> Option<Div> {
        let layer = div().absolute().inset_0().overflow_hidden();
        let t = self.elapsed;
        match self.active? {
            Spell::Visit(visitor) => {
                let accessory = self.accessory;
                Some(
                    layer.child(
                        canvas(
                            |_, _, _| (),
                            move |b, _, w, _| {
                                visitor.paint(w, b.top_center(), t, accessory);
                            },
                        )
                        .size_full(),
                    ),
                )
            }
            Spell::Quill => {
                let pos = window.mouse_position();
                let ink = self.ink.clone();
                Some(
                    layer
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |_, _, w, _| {
                                    for (p, at) in ink {
                                        let strength =
                                            (1. - at.elapsed().as_secs_f32() / 0.42).max(0.);
                                        circle(w, p, 2.4 * strength, rgb(0xffc755).alpha(strength));
                                    }
                                },
                            )
                            .size_full(),
                        )
                        .child(
                            glyph("quill.svg", 42., QUILL)
                                .absolute()
                                .left(pos.x - px(2.))
                                .top(pos.y - px(41.)),
                        ),
                )
            }
            Spell::Fireball => {
                let time = if self.reduced { 1.15 } else { t };
                Some(layer.child(
                    canvas(|_, _, _| (), move |b, _, w, _| fireball(w, b, time)).size_full(),
                ))
            }
            Spell::Roll => {
                let landed = self.reduced || t >= 0.72;
                let face = self.face;
                let message = if !landed {
                    "Rolling…".to_string()
                } else if self.foundry {
                    format!("Foundry VTT  ·  d20  ·  {face}")
                } else if self.reduced {
                    format!("d20  ·  {face}")
                } else if self.triple() {
                    match face {
                        1 => "1  ·  Perhaps today is a good day to take notes instead.".to_string(),
                        20 => "20  ·  ★ ★ ★".to_string(),
                        _ => format!("d20  ·  {face}  ·  ◆ ◆ ◆"),
                    }
                } else if face == 20 {
                    "20  ·  Critical success!".to_string()
                } else if face == 1 {
                    "1  ·  Critical failure!".to_string()
                } else if self.stolen {
                    format!("{face}  ·  The dice goblin strikes!")
                } else {
                    format!("d20  ·  {face}")
                };
                let age = t - 0.72;
                Some(
                    layer
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_col()
                        .when(
                            landed && !self.reduced && (face == 20 || self.triple()),
                            |d| {
                                d.child(
                                    canvas(
                                        |_, _, _| (),
                                        move |b, _, w, _| {
                                            sparks(w, b.top_center() + offset(0., 65.), age, false);
                                        },
                                    )
                                    .absolute()
                                    .inset_0()
                                    .size_full(),
                                )
                            },
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px(5.))
                                .rounded_full()
                                .px_4()
                                .py(px(2.))
                                .bg(color(SELECTED))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(color(if landed && face == 1 {
                                    DANGER
                                } else {
                                    ACCENT
                                }))
                                .child(message),
                        ),
                )
            }
            Spell::Arcade => Some(
                layer.border_2().border_color(color(ACCENT)).child(
                    canvas(
                        |_, _, _| (),
                        |b, _, w, _| {
                            for i in -1..=1 {
                                sprite(
                                    w,
                                    b.top_center() + offset(i as f32 * 29. - 10., 5.),
                                    &[
                                        ".rr.rr.", "rwwrrrr", "rwrrrrr", "rrrrrrr", ".rrrrr.",
                                        "..rrr..", "...r...",
                                    ],
                                    3.,
                                );
                            }
                        },
                    )
                    .size_full(),
                ),
            ),
            _ => None,
        }
    }
}
