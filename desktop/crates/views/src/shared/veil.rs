use gpui::prelude::*;
use gpui::{Div, Hsla, Pixels, Window, div};
use ui::snapped;

use crate::shared::effects;

const STRIPS: usize = 64;
const HAZE: f32 = 0.4;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Edge {
    Top,
    Bottom,
}

pub(crate) fn veil(
    edge: Edge,
    height: Pixels,
    blur: Pixels,
    background: Hsla,
    corner: Option<Pixels>,
    window: &Window,
) -> Div {
    let round = move |strip: Div, radius: Pixels| match edge {
        Edge::Top => strip.rounded_t(radius),
        Edge::Bottom => strip.rounded_b(radius),
    };
    let mut edges: Vec<Pixels> = (0..=STRIPS)
        .map(|slice| snapped(height * (slice as f32 / STRIPS as f32), window))
        .collect();
    if let Some(radius) = corner {
        let end = edges[STRIPS];
        let merged = snapped(radius * 2., window).min(end);
        match edge {
            Edge::Top => {
                edges.retain(|at| *at == Pixels::ZERO || *at >= merged);
                edges.insert(1, merged);
            }
            Edge::Bottom => {
                edges.retain(|at| *at <= end - merged || *at == end);
                edges.insert(edges.len() - 1, end - merged);
            }
        }
    }
    let rounded = match edge {
        Edge::Top => 0,
        Edge::Bottom => edges.len() - 2,
    };
    let strips = edges
        .windows(2)
        .enumerate()
        .filter_map(move |(slice, span)| {
            let cut = span[1] - span[0];
            let across = (span[0] + cut / 2.) / height;
            let held = match edge {
                Edge::Top => 1. - across,
                Edge::Bottom => across,
            };
            (cut > Pixels::ZERO).then(|| {
                div()
                    .flex_none()
                    .w_full()
                    .h(cut)
                    .when_some(corner.filter(|_| slice == rounded), round)
                    .opacity(held.powf(HAZE))
                    .backdrop_blur(blur)
            })
        })
        .collect::<Vec<_>>();

    match effects() {
        true => div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .children(strips),
        false => div()
            .absolute()
            .inset_0()
            .when_some(corner, round)
            .bg(background),
    }
}
