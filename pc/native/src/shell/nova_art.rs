// nova's small pictures for settings and about, the avatar, the chibi with her box and the one reading, loaded once and kept

use crate::gfx::{Gpu, ImageId, Renderer};

pub(crate) struct NovaArt {
    pub avatar: ImageId,
    pub boxed: ImageId,
    pub reading: ImageId,
}

const AVATAR: &[u8] = include_bytes!("../../assets/nova/about_nova_avatar.webp");
const BOX: &[u8] = include_bytes!("../../assets/nova/nova_box.webp");
const READING: &[u8] = include_bytes!("../../assets/nova/nova_reading.webp");

impl NovaArt {
    pub(crate) fn load(gpu: &Gpu, renderer: &mut Renderer) -> Option<Self> {
        Some(Self { avatar: upload(gpu, renderer, AVATAR)?, boxed: upload(gpu, renderer, BOX)?, reading: upload(gpu, renderer, READING)? })
    }
}

fn upload(gpu: &Gpu, renderer: &mut Renderer, bytes: &[u8]) -> Option<ImageId> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut rgba = img.into_raw();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
    Some(renderer.upload_image_premul(gpu, w, h, &rgba))
}
