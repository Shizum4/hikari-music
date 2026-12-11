use gpui::prelude::*;
use gpui::{App, Pixels, px};

use crate::theme::ActiveTheme as _;

pub const GLASS_FILL: f32 = 0.2;
pub const GLASS_BLUR: Pixels = px(8.);

pub fn blurring(cx: &App) -> bool {
    cx.theme().blur
}

pub fn glass<E: Styled>(element: E, cx: &App) -> E {
    let theme = cx.theme();

    element
        .bg(theme.popover.opacity(GLASS_FILL))
        .backdrop_blur(GLASS_BLUR)
}

pub fn frost<E: Styled>(element: E) -> E {
    element.backdrop_blur(GLASS_BLUR)
}
