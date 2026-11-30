use gpui::{Pixels, SharedString, TextRun, Window, px};
use i18n::t;

const HEADER: f32 = 0.75;

pub const LEADING: f32 = 1.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    Square,
    Subtle,
    Rounded,
    Round,
}

impl Rounding {
    pub const ALL: [Self; 4] = [Self::Square, Self::Subtle, Self::Rounded, Self::Round];

    pub fn id(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Subtle => "subtle",
            Self::Rounded => "rounded",
            Self::Round => "round",
        }
    }

    pub fn label(self) -> SharedString {
        match self {
            Self::Square => t!("corners-square"),
            Self::Subtle => t!("corners-subtle"),
            Self::Rounded => t!("corners-rounded"),
            Self::Round => t!("corners-round"),
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "square" => Self::Square,
            "rounded" => Self::Rounded,
            "round" => Self::Round,
            _ => Self::Subtle,
        }
    }

    pub fn radius(self) -> Pixels {
        match self {
            Self::Square => px(0.),
            Self::Subtle => px(6.),
            Self::Rounded => px(12.),
            Self::Round => px(20.),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Metrics {
    pub row: Pixels,
    pub header: Pixels,
    pub pad: Pixels,
    pub inset: Pixels,
    pub control: Pixels,
    pub control_small: Pixels,
    pub field: Pixels,
    pub title_bar: Pixels,
    pub player_bar: Pixels,
    pub list_row: Pixels,
    pub thumb: Pixels,
    pub thumb_large: Pixels,
    pub cover: Pixels,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new(px(14.))
    }
}

impl Metrics {
    /// Every size follows the body text size, so zooming (Ctrl +/-, Ctrl scroll) scales the whole
    /// layout; at the default 14 px these are the design's own values.
    pub fn new(base: Pixels) -> Self {
        let k = base / px(14.);
        let scaled = |value: f32| px((value * k).round());
        let row = scaled(42.);

        Self {
            row,
            header: px((row / px(1.) * HEADER).round()),
            pad: scaled(8.),
            inset: scaled(24.),
            control: scaled(32.),
            control_small: scaled(26.),
            field: scaled(40.),
            title_bar: scaled(36.),
            player_bar: scaled(72.),
            list_row: scaled(52.),
            thumb: scaled(34.),
            // YouTube Music's list thumbnail
            thumb_large: scaled(48.),
            cover: scaled(140.),
        }
    }
}

#[derive(Clone, Copy)]
pub enum Text {
    Tiny,
    Small,
    Label,
    Body,
    Large,
    Title,
    Display,
}

impl Text {
    /// Hikari's type scale over a 14 px body (Theme.kt `type`): labelSmall 11, bodySmall 12,
    /// labelMedium 12, bodyMedium 14, titleLarge 20, headlineSmall 24, headlineMedium 28.
    pub(crate) fn ratio(self) -> f32 {
        match self {
            Self::Tiny => 11. / 14.,
            Self::Small => 12. / 14.,
            Self::Label => 12. / 14.,
            Self::Body => 1.,
            Self::Large => 20. / 14.,
            Self::Title => 24. / 14.,
            Self::Display => 28. / 14.,
        }
    }
}

const INSET: f32 = 0.25;
const BORDER: Pixels = px(1.);

pub fn snapped(value: Pixels, window: &Window) -> Pixels {
    let scale = window.scale_factor();
    px((value / px(1.) * scale).round() / scale)
}

pub fn text_width(text: impl Into<SharedString>, window: &Window) -> Pixels {
    let text = text.into();
    if text.is_empty() {
        return Pixels::ZERO;
    }

    let style = window.text_style();
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let size = style.font_size.to_pixels(window.rem_size());

    window
        .text_system()
        .shape_line(text, size, &[run], None)
        .width
}

pub fn tucked(radius: Pixels, window: &Window) -> Pixels {
    (radius - window.rem_size() * INSET - BORDER).max(Pixels::ZERO)
}
