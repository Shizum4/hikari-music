// nova lying at her laptop, one flat drawing kept alive the way the phone keeps its welcome girl, with a slow breath, a sway of head and hair, and a few drifting sparkles

use crate::gfx::{Gpu, ImageId, Rect, Renderer, Scene};
use resvg::{tiny_skia, usvg};
use std::f32::consts::{PI, TAU};

// the picture's own size, so layouts can keep its shape
pub(crate) const ART_WIDTH: f32 = 1274.0;
pub(crate) const ART_HEIGHT: f32 = 668.0;
pub(crate) const ASPECT: f32 = ART_WIDTH / ART_HEIGHT;

// everything repeats every this many seconds so it loops like a wallpaper, the same loop as the phone
const LOOP_SECS: f32 = 8.0;
const STRIPS: usize = 48;
// the laptop sits left of this and must never sway with her hair
const LAPTOP_EDGE: f32 = 0.32;

const BYTES_ART: &[u8] = include_bytes!("../../assets/onboarding/nova_laptop.webp");

pub(crate) struct NovaTextures {
    art: ImageId,
    sparkle: ImageId,
}

impl NovaTextures {
    pub(crate) fn load(gpu: &Gpu, renderer: &mut Renderer) -> Option<Self> {
        let img = image::load_from_memory(BYTES_ART).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        let mut rgba = img.into_raw();
        premultiply(&mut rgba);
        let art = renderer.upload_image_premul(gpu, w, h, &rgba);
        let sparkle = upload_sparkle(gpu, renderer)?;
        Some(Self { art, sparkle })
    }

    pub(crate) fn dispose(self, renderer: &mut Renderer) {
        renderer.remove_image(self.art);
        renderer.remove_image(self.sparkle);
    }
}

#[derive(Default)]
pub(crate) struct NovaMotion;

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl NovaMotion {
    // draws her fitted into bounds and sitting on its bottom edge
    pub(crate) fn draw(&mut self, scene: &mut Scene, tex: &NovaTextures, bounds: Rect, t: f32, animated: bool, opacity: f32) {
        if opacity <= 0.001 {
            return;
        }
        let scale = (bounds.w / ART_WIDTH).min(bounds.h / ART_HEIGHT);
        let (dw, dh) = (ART_WIDTH * scale, ART_HEIGHT * scale);
        let ox = bounds.x + (bounds.w - dw) * 0.5;
        let oy = bounds.y + (bounds.h - dh);

        let turn = TAU * (t / LOOP_SECS);
        let breath = if animated { (turn * 2.0).sin() } else { 0.0 };
        // breathing lifts her a touch from the bottom of the picture
        scene.push_transform(1.0 + 0.0042 * breath, (ox + dw * 0.5, oy + dh), (0.0, 0.0));

        if !animated {
            scene.image(tex.art, Rect::new(ox, oy, dw, dh), 0.0, opacity);
        } else {
            let sway_amp = 0.0046 * dh;
            let ripple_amp = 0.0034 * dh;
            let head_sway = 0.75 * turn.sin() + 0.2 * (turn * 2.0 + 0.8).sin();
            let step = dh / STRIPS as f32;
            for i in 0..STRIPS {
                let v0 = i as f32 / STRIPS as f32;
                let v1 = (i + 1) as f32 / STRIPS as f32;
                let y = (v0 + v1) * 0.5;
                // the head and hair move most, her body and the laptop stay put
                let head_w = 1.0 - smoothstep(0.16, 0.72, y);
                let hair_w = smoothstep(0.08, 0.26, y) * (1.0 - smoothstep(0.50, 0.70, y));
                let dx = sway_amp * head_sway * head_w + ripple_amp * hair_w * (turn * 2.0 - y * 7.0 - 0.6).sin();
                // each strip runs a hair into the next so the seam never shows
                let (top, h) = (oy + v0 * dh, step + 0.8);
                let v_end = (v1 + 0.8 / dh).min(1.0);
                if y > 0.5 {
                    let split = ox + dw * LAPTOP_EDGE;
                    scene.image_uv(tex.art, Rect::new(ox, top, dw * LAPTOP_EDGE, h), [0.0, v0, LAPTOP_EDGE, v_end], 0.0, opacity);
                    scene.image_uv(tex.art, Rect::new(split + dx, top, dw * (1.0 - LAPTOP_EDGE), h), [LAPTOP_EDGE, v0, 1.0, v_end], 0.0, opacity);
                } else {
                    scene.image_uv(tex.art, Rect::new(ox + dx, top, dw, h), [0.0, v0, 1.0, v_end], 0.0, opacity);
                }
            }
        }

        // a few of hikari's sparkles rising near her, one after another, never all at once
        if animated {
            const SPOTS: [(f32, f32, f32); 6] = [(0.60, 0.20, 9.0), (0.80, 0.34, 11.0), (0.46, 0.10, 12.5), (0.72, 0.08, 10.0), (0.90, 0.52, 13.0), (0.54, 0.36, 14.0)];
            for (k, (sx, sy, secs)) in SPOTS.iter().enumerate() {
                let phase = (t / secs + k as f32 * 0.37).fract();
                let glow = (phase * PI).sin().powi(2);
                let size = dh * 0.046 * (0.7 + 0.15 * (k % 3) as f32);
                let (cx, cy) = (ox + dw * sx + (turn + k as f32).sin() * dh * 0.01, oy + dh * sy - phase * dh * 0.14);
                scene.image(tex.sparkle, Rect::new(cx - size * 0.5, cy - size * 0.5, size, size), 0.0, opacity * glow * 0.85);
            }
        }
        scene.pop_transform();
    }
}

// hikari's four point sparkle, orange, drawn once crisp
fn upload_sparkle(gpu: &Gpu, renderer: &mut Renderer) -> Option<ImageId> {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64"><path d="M32 2 L38.5 25.5 L62 32 L38.5 38.5 L32 62 L25.5 38.5 L2 32 L25.5 25.5 Z" fill="#FFBB80"/></svg>"##;
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(64, 64)?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    Some(renderer.upload_image_premul(gpu, 64, 64, pixmap.data()))
}

fn premultiply(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_art_decodes_at_its_declared_size() {
        let img = image::load_from_memory(BYTES_ART).expect("nova art should decode");
        assert_eq!((img.width() as f32, img.height() as f32), (ART_WIDTH, ART_HEIGHT));
    }
}
