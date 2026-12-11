use std::sync::{Arc, OnceLock};

use gpui::prelude::*;
use gpui::{Div, RenderImage, Window, div, img, px};
use image::{Frame, RgbaImage};

const TILE: u32 = 512;
const PUSH: u8 = 2;

fn tile() -> Arc<RenderImage> {
    static TILED: OnceLock<Arc<RenderImage>> = OnceLock::new();

    TILED
        .get_or_init(|| {
            let mut seed = 0x2545_f491_4f6c_dd1d_u64;
            let mut roll = move || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed
            };
            let mut pixels = RgbaImage::new(TILE, TILE);
            for pixel in pixels.pixels_mut() {
                let draw = roll();
                let level = match draw & 1 {
                    0 => 0,
                    _ => 255,
                };
                let alpha = (draw >> 8) as u8 % (PUSH + 1);
                *pixel = image::Rgba([level, level, level, alpha]);
            }
            Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
        })
        .clone()
}

pub fn grain(window: &Window) -> Div {
    let scale = window.scale_factor().max(1.);
    let side = TILE as f32 / scale;
    let viewport = window.viewport_size();
    let across = (viewport.width.as_f32() / side).ceil().max(1.) as usize;
    let down = (viewport.height.as_f32() / side).ceil().max(1.) as usize;

    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .children((0..down).flat_map(move |row| {
            (0..across).map(move |column| {
                img(tile())
                    .absolute()
                    .left(px(column as f32 * side))
                    .top(px(row as f32 * side))
                    .w(px(side))
                    .h(px(side))
            })
        }))
}
