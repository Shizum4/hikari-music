
use std::cell::Cell;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{App, Bounds, Context, Hsla, Render, Rgba, Window, canvas, div, point, px};
use state::Sonora;
use ui::{ActiveTheme as _, Theme};

const BLOBS: usize = 5;
const BLUR_FULL: f32 = 4.;
const DOWNSCALE: f32 = 4.;
const SHADE: f32 = 0.55;

const SPECS: [(f32, f32, f32, f32, f32, f32, f32); BLOBS] = [
    (0.22, 0.30, 1.10, 34., 0.0, 0.13, 0.10),
    (0.80, 0.24, 1.00, 27., 1.7, 0.11, 0.13),
    (0.52, 0.68, 1.20, 41., 3.4, 0.14, 0.09),
    (0.12, 0.78, 0.90, 24., 5.1, 0.10, 0.12),
    (0.85, 0.72, 0.72, 31., 2.5, 0.12, 0.11),
];

const DISCS: usize = 24;
const DISC_FAINT: f32 = 0.027;
const DISC_STRONG: f32 = 0.079;
const WASH: f32 = 0.8;

pub(crate) struct Ambient {
    started: Instant,
    stepped: Instant,
    bounds: Rc<Cell<Bounds<gpui::Pixels>>>,
    painted: Option<[Hsla; BLOBS]>,
}

impl Ambient {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let settings = Sonora::global(cx).settings.clone();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();

        let now = Instant::now();
        Self {
            started: now,
            stepped: now,
            bounds: Rc::new(Cell::new(Bounds::default())),
            painted: None,
        }
    }

    fn wash(&mut self, target: [Hsla; BLOBS], animates: bool) -> [Hsla; BLOBS] {
        let now = Instant::now();
        let step = now.duration_since(self.stepped).as_secs_f32();
        self.stepped = now;

        let painted = match self.painted {
            Some(painted) if animates => {
                let delta = 1. - (-step / WASH).exp();
                std::array::from_fn(|index| blend(painted[index], target[index], delta))
            }
            _ => target,
        };
        self.painted = Some(painted);
        painted
    }

    fn colors(theme: &Theme) -> [Hsla; BLOBS] {
        let neutral = |light: f32| Hsla {
            h: 0.06,
            s: 0.12,
            l: light,
            a: 1.,
        };
        let floor = (0.13 + theme.background.l * 0.8).clamp(0.13, 0.30);

        let Some(tint) = theme.tint else {
            return [
                neutral(floor),
                neutral(floor + 0.025),
                neutral(floor + 0.05),
                neutral(floor + 0.015),
                neutral(floor + 0.04),
            ];
        };
        let accent = theme.accent(tint);
        let base = Hsla {
            h: accent.h,
            s: (accent.s * 0.9 + 0.04).clamp(0.45, 0.75),
            l: (0.40 + (accent.l - 0.45) * 0.5).clamp(0.28, 0.52),
            a: 1.,
        };
        let second = match theme.tint_secondary {
            Some(second) => Hsla {
                h: second.h,
                s: (second.s * 0.9).clamp(0.4, 0.72),
                l: (0.38 + (second.l - 0.45) * 0.5).clamp(0.28, 0.5),
                a: 1.,
            },
            None => neutral(floor + 0.03),
        };
        [
            base,
            Hsla {
                l: (base.l + 0.14).clamp(0.3, 0.62),
                s: (base.s - 0.08).clamp(0.4, 0.75),
                ..base
            },
            second,
            Hsla {
                l: (base.l - 0.13).clamp(0.18, 0.45),
                s: (base.s + 0.04).clamp(0.45, 0.8),
                ..base
            },
            Hsla {
                h: (base.h + 0.97).rem_euclid(1.),
                l: (base.l - 0.16).clamp(0.16, 0.4),
                s: (base.s - 0.02).clamp(0.4, 0.78),
                ..base
            },
        ]
    }
}

impl Render for Ambient {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let animates =
            ui::motion::animates(cx) && Sonora::global(cx).settings.read(cx).ambient_motion();
        let elapsed = match animates {
            true => {
                window.request_animation_frame();
                self.started.elapsed().as_secs_f32()
            }
            false => 0.,
        };
        let colors = self.wash(Self::colors(&theme), animates);
        let clarity = match theme.transparent {
            true => theme.background.a,
            false => 1.,
        };
        let bounds = self.bounds.get();
        let wide = bounds.size.width.as_f32().max(1.) / DOWNSCALE;
        let high = bounds.size.height.as_f32().max(1.) / DOWNSCALE;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let radius = crate::chrome::window_radius(Sonora::global(cx).settings.read(cx), cx, window);
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let radius: Option<gpui::Pixels> = None;

        div()
            .id("ambient")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .when_some(radius, |this, radius| this.rounded(radius))
            .opacity(clarity)
            .child(
                canvas(
                    {
                        let bounds = self.bounds.clone();
                        move |got, _, _| bounds.set(got)
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when_some(radius, |this, radius| this.rounded(radius))
                    .bg(shaded(Hsla {
                        a: 1.,
                        ..theme.background
                    })),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when_some(radius, |this, radius| {
                        this.fade_edges(radius * 2., radius * 2.)
                            .fade_sides(radius * 2., radius * 2.)
                    })
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .w(px(wide))
                            .h(px(high))
                            .layer_scale(DOWNSCALE)
                            .layer_scale_origin(point(0., 0.))
                            .blur(px(BLUR_FULL / window.scale_factor()))
                            .children(SPECS.iter().enumerate().map(|(index, spec)| {
                                let (base_x, base_y, size, period, phase, amp_x, amp_y) = *spec;
                                let spin = TAU * elapsed / period;
                                let x = base_x + amp_x * (spin + phase).sin();
                                let y = base_y + amp_y * (spin * 0.83 + phase * 1.7).cos();
                                let grown = wide.min(high)
                                    * size
                                    * (1. + 0.12 * (spin * 0.6 + phase * 2.3).sin());
                                let color = colors[index];
                                div()
                                    .absolute()
                                    .left(px(x * wide - grown / 2.))
                                    .top(px(y * high - grown / 2.))
                                    .size(px(grown))
                                    .children((0..DISCS).map(move |step| {
                                        let fraction = 1.
                                            - step as f32 / DISCS as f32 * (1. - 1. / DISCS as f32);
                                        let opacity = DISC_FAINT
                                            + step as f32 / (DISCS as f32 - 1.)
                                                * (DISC_STRONG - DISC_FAINT);
                                        let stepped = grown * fraction;
                                        div()
                                            .absolute()
                                            .left(px((grown - stepped) / 2.))
                                            .top(px((grown - stepped) / 2.))
                                            .size(px(stepped))
                                            .rounded_full()
                                            .bg(shaded(color).opacity(opacity))
                                    }))
                            })),
                    ),
            )
            .child(ui::grain(window))
    }
}

pub(crate) fn shown(cx: &App) -> bool {
    Sonora::global(cx).settings.read(cx).ambient()
}

fn shaded(color: Hsla) -> Hsla {
    let rgba = Rgba::from(color);
    let kept = 1. - SHADE;

    Hsla::from(Rgba {
        r: rgba.r * kept,
        g: rgba.g * kept,
        b: rgba.b * kept,
        a: rgba.a,
    })
}

fn blend(from: Hsla, to: Hsla, delta: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let channel = |from: f32, to: f32| from + (to - from) * delta;

    Hsla::from(Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a: channel(from.a, to.a),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tinted(hue: f32) -> Theme {
        let mut theme = Theme::dark();
        theme.tint = Some(Hsla {
            h: hue,
            s: 0.6,
            l: 0.4,
            a: 1.,
        });
        theme.selection = Hsla {
            h: hue,
            s: 0.7,
            l: 0.44,
            a: 1.,
        };
        theme.tint_secondary = Some(Hsla {
            h: (hue + 0.5).rem_euclid(1.),
            s: 0.6,
            l: 0.4,
            a: 1.,
        });
        theme
    }

    #[test]
    fn accent_theme_yields_its_family() {
        let colors = Ambient::colors(&tinted(0.78));

        for (index, color) in colors.iter().enumerate() {
            if index == 2 {
                let gap = (color.h - 0.28).abs().min(1. - (color.h - 0.28).abs());
                assert!(gap < 0.06, "second hue was {}", color.h);
                continue;
            }
            let gap = (color.h - 0.78).abs().min(1. - (color.h - 0.78).abs());
            assert!(gap < 0.06, "hue was {}", color.h);
        }
        assert!(colors[1].l > colors[0].l, "highlight lifts");
        assert!(colors[3].l < colors[0].l, "shadow sinks");
    }

    #[test]
    fn untinted_theme_yields_neutrals() {
        let colors = Ambient::colors(&Theme::dark());

        assert!(colors.iter().all(|color| color.s < 0.2));
    }
}
