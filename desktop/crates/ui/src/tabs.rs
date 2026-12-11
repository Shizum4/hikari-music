use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Background, Div, ElementId, Hsla, Pixels, ScrollHandle, ScrollWheelEvent,
    Stateful, StyleRefinement, Window, div, ease_in_out, linear_color_stop, linear_gradient, px,
};

use crate::button::Button;
use crate::glass::{blurring, glass};
use crate::glide::Glide;
use crate::motion::{Motion, Motioned as _, animates};
use crate::theme::ActiveTheme as _;

const LINE: f32 = 1.;
const INDENT: f32 = 16.;
const ICON: f32 = 20.;
const PAD: f32 = 0.25;
const FADE: f32 = 32.;
const EDGE: Pixels = px(1.);
const HUSH: Motion = Motion::Base;

#[derive(IntoElement)]
pub struct Tabs {
    base: Div,
    items: Vec<AnyElement>,
}

#[derive(IntoElement)]
pub struct TabBar {
    base: Div,
    id: ElementId,
    items: Vec<Button>,
    blurred: bool,
}

impl TabBar {
    #[track_caller]
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            base: div(),
            id: id.into(),
            items: Vec::new(),
            blurred: false,
        }
    }

    pub fn items(mut self, items: impl IntoIterator<Item = Button>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    pub fn blurred(mut self) -> Self {
        self.blurred = true;
        self
    }
}

impl Styled for TabBar {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Wash {
    Full,
    Leaving(f32),
    None,
}

#[derive(Clone, Copy, Default)]
struct Edge {
    shown: bool,
    leaving: Option<Instant>,
}

struct Rail {
    scroll: ScrollHandle,
    glide: Glide,
    seen: Cell<(Pixels, Pixels)>,
    edges: Cell<[Edge; 2]>,
}

impl Rail {
    fn new() -> Self {
        Self {
            scroll: ScrollHandle::new(),
            glide: Glide::default(),
            seen: Cell::new((Pixels::ZERO, Pixels::ZERO)),
            edges: Cell::new([Edge::default(); 2]),
        }
    }

    fn washes(&self, wanted: [bool; 2], animates: bool) -> [Wash; 2] {
        let span = HUSH.span();
        let mut edges = self.edges.get();
        let mut washes = [Wash::None; 2];

        for (side, want) in wanted.into_iter().enumerate() {
            let edge = &mut edges[side];
            if want {
                *edge = Edge {
                    shown: true,
                    leaving: None,
                };
                washes[side] = Wash::Full;
                continue;
            }
            if edge.shown {
                *edge = Edge {
                    shown: false,
                    leaving: animates.then(Instant::now),
                };
            } else if edge.leaving.is_some_and(|since| since.elapsed() >= span) {
                edge.leaving = None;
            }
            washes[side] = match edge.leaving {
                Some(since) => Wash::Leaving(remaining(since, span)),
                None => Wash::None,
            };
        }

        self.edges.set(edges);
        washes
    }

    fn reach(&self) -> (Pixels, Pixels) {
        let hidden = self.scroll.max_offset().x.max(Pixels::ZERO);
        (
            (-self.scroll.offset().x).clamp(Pixels::ZERO, hidden),
            hidden,
        )
    }
}

#[derive(Clone)]
struct Rails {
    scroll: ScrollHandle,
    glide: Glide,
    washes: [Wash; 2],
}

impl RenderOnce for TabBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            mut base,
            id,
            items,
            blurred,
        } = self;
        let theme = *cx.theme();
        let glassy = blurred && blurring(cx);
        let rem = window.rem_size();
        let overrides = std::mem::take(base.style());
        let rounding = overrides
            .corner_radii
            .top_left
            .map(|length| length.to_pixels(rem))
            .unwrap_or(theme.radius)
            .max(px(0.));
        let radius = (rounding - rem * PAD).max(px(0.));
        let capped = overrides.max_size.width.is_some();
        let moving = animates(cx);
        let rails = capped.then(|| {
            let rail = window.use_keyed_state((id.clone(), "rail"), cx, |_, _| Rail::new());
            let rail = rail.read(cx);
            rail.glide.sync(&rail.scroll);

            let (at, hidden) = rail.reach();
            if rail.seen.replace((at, hidden)) != (at, hidden) {
                window.request_animation_frame();
            }
            Rails {
                scroll: rail.scroll.clone(),
                glide: rail.glide.clone(),
                washes: rail.washes([at > EDGE, at < hidden - EDGE], moving),
            }
        });

        let row = div()
            .id(id)
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .when_some(rails.clone(), |row, rails| {
                row.overflow_x_scroll()
                    .track_scroll(&rails.scroll)
                    .on_scroll_wheel(move |event: &ScrollWheelEvent, window, cx| {
                        if event.modifiers.control {
                            return;
                        }
                        if rails.scroll.max_offset().x <= Pixels::ZERO {
                            return;
                        }
                        match event.delta.precise() {
                            true => rails.glide.sync(&rails.scroll),
                            false => rails.glide.nudge(&rails.scroll, window),
                        }
                        cx.stop_propagation();
                    })
            })
            .children(
                items
                    .into_iter()
                    .map(|item| item.flex_shrink_0().rounded(radius)),
            );
        let row = match (glassy, rails.as_ref()) {
            (true, Some(rails)) => {
                if rails
                    .washes
                    .iter()
                    .any(|wash| matches!(wash, Wash::Leaving(_)))
                {
                    window.request_animation_frame();
                }
                masked(row, rails.washes).into_any_element()
            }
            _ => row.into_any_element(),
        };

        let mut bar = base
            .relative()
            .flex()
            .p_1()
            .rounded(theme.radius)
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .when(blurred, |bar| bar.shadow_sm())
            .when(glassy, |bar| glass(bar, cx))
            .child(row)
            .when_some(rails.filter(|_| !glassy), |bar, rails| {
                bar.children(
                    rails
                        .washes
                        .into_iter()
                        .enumerate()
                        .filter_map(|(side, wash)| fade(theme.secondary, radius, side == 0, wash)),
                )
            });

        bar.style().refine(&overrides);
        bar
    }
}

fn fade(fill: Hsla, radius: Pixels, leading: bool, wash: Wash) -> Option<AnyElement> {
    let angle = match leading {
        true => 90.,
        false => 270.,
    };
    let strip = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(FADE))
        .bg(melting(fill, angle, 1.));
    let strip = match leading {
        true => strip.left_0().rounded_l(radius),
        false => strip.right_0().rounded_r(radius),
    };

    match wash {
        Wash::None => None,
        Wash::Full => Some(strip.into_any_element()),
        Wash::Leaving(_) => Some(
            strip
                .motion(("tab-fade", usize::from(leading)), HUSH, move |strip, t| {
                    strip.bg(melting(fill, angle, 1. - t))
                })
                .into_any_element(),
        ),
    }
}

fn masked(row: Stateful<Div>, washes: [Wash; 2]) -> Stateful<Div> {
    let width = |wash| match wash {
        Wash::Full => px(FADE),
        Wash::Leaving(left) => px(FADE) * left,
        Wash::None => Pixels::ZERO,
    };
    match washes {
        [Wash::None, Wash::None] => row,
        [leading, trailing] => row.fade_sides(width(leading), width(trailing)),
    }
}

fn remaining(since: Instant, span: Duration) -> f32 {
    match span.is_zero() {
        true => 0.,
        false => 1. - ease_in_out((since.elapsed().as_secs_f32() / span.as_secs_f32()).min(1.)),
    }
}

fn melting(fill: Hsla, angle: f32, strength: f32) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(fill.opacity(strength), 0.),
        linear_color_stop(fill.opacity(0.), 1.),
    )
}

impl Default for Tabs {
    fn default() -> Self {
        Self::new()
    }
}

impl Tabs {
    pub fn new() -> Self {
        Self {
            base: div(),
            items: Vec::new(),
        }
    }

    pub fn items(mut self, items: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.items = items
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect();
        self
    }
}

impl Styled for Tabs {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for Tabs {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { mut base, items } = self;
        let theme = cx.theme();
        let height = theme.metrics.control;
        let middle = height / 2.;
        let border = theme.sidebar_border;
        let overrides = std::mem::take(base.style());

        let mut tabs = base
            .relative()
            .flex()
            .flex_col()
            .gap_1()
            .ml(px(INDENT))
            .child(
                div()
                    .absolute()
                    .left(px(ICON - INDENT))
                    .top_0()
                    .bottom(middle)
                    .w(px(LINE))
                    .bg(border),
            )
            .children(items.into_iter().map(|item| {
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .h(height)
                    .pl_3()
                    .child(div().flex().flex_1().child(item))
            }));

        tabs.style().refine(&overrides);
        tabs
    }
}
