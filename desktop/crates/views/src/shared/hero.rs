use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, ElementId, Entity, FontWeight, MouseButton, MouseDownEvent, SharedString,
    Window, div, relative,
};
use i18n::t;
use music::{Album, Track};
use state::{Origin, Playback};
use ui::{
    ActiveTheme as _, Artwork, Button, ExplicitBadge, LEADING, Pin, Pinnable as _, TableState,
    Text, upper,
};

use crate::shared::tracks::{self, TrackSource};

/// One copyright line, with a © in front unless the provider already led it with © or ℗.
pub(crate) fn copyright_notice(text: &str) -> SharedString {
    match text.starts_with(['©', '℗']) {
        true => SharedString::from(text.to_owned()),
        false => t!("song-copyright", notice = text),
    }
}

/// The notices an album page prints under its tracks: the provider's copyright lines, or the
/// label behind ℗ when the provider names only that. Empty when it names neither.
pub(crate) fn copyright_notices(album: &Album) -> Vec<SharedString> {
    if !album.copyrights.is_empty() {
        return album
            .copyrights
            .iter()
            .map(|line| copyright_notice(line))
            .collect();
    }
    match album.label.trim() {
        "" => Vec::new(),
        label => vec![t!("album-label", label = label)],
    }
}

pub(crate) fn release_date_label(value: &str) -> SharedString {
    let parts: Vec<_> = value.split('-').collect();
    if parts.len() != 3 {
        return SharedString::from(value.to_owned());
    }
    let month = match parts[1] {
        "01" => t!("month-1"),
        "02" => t!("month-2"),
        "03" => t!("month-3"),
        "04" => t!("month-4"),
        "05" => t!("month-5"),
        "06" => t!("month-6"),
        "07" => t!("month-7"),
        "08" => t!("month-8"),
        "09" => t!("month-9"),
        "10" => t!("month-10"),
        "11" => t!("month-11"),
        "12" => t!("month-12"),
        _ => return SharedString::from(value.to_owned()),
    };
    let day = parts[2].trim_start_matches('0');

    t!("date-full", month = &month, day = day, year = parts[0])
}

#[derive(IntoElement, Default)]
pub(crate) struct HeroMetaStrip {
    items: Vec<AnyElement>,
    size: Option<gpui::Pixels>,
}

impl HeroMetaStrip {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.items
            .push(div().flex_none().child(text.into()).into_any_element());
        self
    }

    pub(crate) fn item(mut self, item: impl IntoElement) -> Self {
        self.items.push(item.into_any_element());
        self
    }

    pub(crate) fn size(mut self, size: gpui::Pixels) -> Self {
        self.size = Some(size);
        self
    }
}

impl RenderOnce for HeroMetaStrip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *cx.theme();
        let mut strip = div()
            .flex()
            .flex_wrap()
            .items_center()
            .min_w_0()
            .gap_1()
            .when(self.size.is_some(), |this| this.justify_center())
            .text_size(self.size.unwrap_or(theme.text(Text::Small)))
            .text_color(theme.muted_foreground);

        for (index, item) in self.items.into_iter().enumerate() {
            strip = strip.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .when(index > 0, |this| this.child("•"))
                    .child(item),
            );
        }

        strip
    }
}

enum Listing {
    Owned(Vec<Track>),
    Listed(Entity<TableState<TrackSource>>),
}

impl Listing {
    fn first(&self, cx: &App) -> Option<usize> {
        match self {
            Self::Owned(tracks) => tracks.iter().position(|track| track.playable),
            Self::Listed(table) => tracks::first_playable(table, cx),
        }
    }

    fn holds(&self, id: &str, cx: &App) -> bool {
        match self {
            Self::Owned(tracks) => tracks.iter().any(|track| track.id.as_deref() == Some(id)),
            Self::Listed(table) => tracks::holds(table, id, cx),
        }
    }

    fn queue(&self, cx: &App) -> Vec<Track> {
        match self {
            Self::Owned(tracks) => tracks.clone(),
            Self::Listed(table) => tracks::ordered(table, cx),
        }
    }

    fn whence(&self, cx: &App) -> Option<Origin> {
        match self {
            Self::Owned(_) => None,
            Self::Listed(table) => tracks::whence(table, cx),
        }
    }
}

#[derive(IntoElement)]
pub(crate) struct HeroPlayButton {
    id: ElementId,
    label: SharedString,
    listing: Listing,
    from: Option<Origin>,
    shuffled: bool,
    round: bool,
    playback: Entity<Playback>,
}

impl HeroPlayButton {
    /// YouTube Music's header buttons: play as a 64 px filled circle, shuffle as a 40 px one.
    pub(crate) fn round(mut self) -> Self {
        self.round = true;
        self
    }

    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        tracks: Vec<Track>,
        playback: Entity<Playback>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            listing: Listing::Owned(tracks),
            from: None,
            shuffled: false,
            round: false,
            playback,
        }
    }

    pub(crate) fn from(mut self, origin: Option<Origin>) -> Self {
        self.from = origin;
        self
    }

    /// The Shuffle button beside Play: an icon-only outline button that turns shuffle on and
    /// starts the tracks from a random one, never mirroring the transport state.
    pub(crate) fn shuffle(
        id: impl Into<ElementId>,
        tracks: Vec<Track>,
        playback: Entity<Playback>,
    ) -> Self {
        Self {
            shuffled: true,
            ..Self::new(id, SharedString::default(), tracks, playback)
        }
    }

    /// `shuffle` over a table's rows, in their displayed order.
    pub(crate) fn shuffle_listed(
        id: impl Into<ElementId>,
        table: &Entity<TableState<TrackSource>>,
        playback: Entity<Playback>,
    ) -> Self {
        Self {
            shuffled: true,
            ..Self::listed(id, SharedString::default(), table, playback)
        }
    }

    pub(crate) fn listed(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        table: &Entity<TableState<TrackSource>>,
        playback: Entity<Playback>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            listing: Listing::Listed(table.clone()),
            from: None,
            shuffled: false,
            round: false,
            playback,
        }
    }

    fn shuffle_button(self, cx: &App) -> Button {
        let disabled = self.listing.first(cx).is_none();
        let listing = self.listing;
        let from = self.from;
        let playback = self.playback;
        let theme = *cx.theme();

        Button::new(self.id)
            .icon("icons/shuffle.svg")
            .tooltip("play-shuffle")
            .outline()
            .when(self.round, |this| round_button(this, &theme))
            .disabled(disabled)
            .on_click(move |_, _, cx| {
                let queued = listing.queue(cx);
                let from = from.clone().or_else(|| listing.whence(cx));
                playback.update(cx, |playback, cx| playback.shuffle_any(queued, from, cx));
            })
    }
}

impl RenderOnce for HeroPlayButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.shuffled {
            return div().flex().child(self.shuffle_button(cx));
        }
        let playing = {
            let playback = self.playback.read(cx);
            let current = playback.track().and_then(|track| track.id.as_deref());
            current
                .filter(|current| self.listing.holds(current, cx))
                .and_then(|_| playback.control())
        };
        let (label, icon) = match playing {
            Some(true) => (t!("play-pause"), "icons/pause.svg"),
            Some(false) => (t!("play-resume"), "icons/play.svg"),
            None => (self.label, "icons/play.svg"),
        };
        let disabled = self.listing.first(cx).is_none();
        let listing = self.listing;
        let from = self.from;
        let playback = self.playback;

        let theme = *cx.theme();
        let round = self.round;
        div().flex().child(
            Button::new(self.id)
                .when_else(
                    round,
                    |this| {
                        this.tooltip("common-play")
                            .icon(match icon {
                                "icons/pause.svg" => "icons/pause-filled.svg",
                                _ => "icons/play-filled.svg",
                            })
                            .size(theme.zoomed(64.))
                            .icon_size(theme.zoomed(32.))
                            .px_0()
                            .rounded_full()
                    },
                    |this| this.label(label).icon(icon),
                )
                .primary()
                .disabled(disabled)
                .on_click(move |_, _, cx| {
                    playback.update(cx, |playback, cx| match playing {
                        Some(_) => playback.toggle_play(cx),
                        None => {
                            let queued = listing.queue(cx);
                            let from = from.clone().or_else(|| listing.whence(cx));
                            playback.start_any(queued, from, cx)
                        }
                    });
                }),
        )
    }
}

type DragStart = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub(crate) struct PageHero {
    id: ElementId,
    title: SharedString,
    cover: Option<String>,
    fallback: Option<SharedString>,
    accent: bool,
    eyebrow: Option<SharedString>,
    meta: Option<AnyElement>,
    actions: Option<AnyElement>,
    circle: bool,
    explicit: bool,
    drag_start: Option<DragStart>,
    pin: Option<Pin>,
    stacked: bool,
    immersive: Option<gpui::Pixels>,
}

impl PageHero {
    pub(crate) fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            cover: None,
            fallback: None,
            accent: false,
            eyebrow: None,
            meta: None,
            actions: None,
            circle: false,
            explicit: false,
            drag_start: None,
            pin: None,
            stacked: false,
            immersive: None,
        }
    }

    /// YouTube Music's artist header: the picture across the page fading into the background,
    /// with the name, facts and actions over its foot at the page's gutter.
    pub(crate) fn immersive(mut self, gutter: gpui::Pixels) -> Self {
        self.immersive = Some(gutter);
        self
    }

    /// YouTube Music's album and playlist column: the 264 px cover over a centred 28 px title,
    /// the kind, the facts and the actions.
    pub(crate) fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    pub(crate) fn pin(mut self, pin: Option<Pin>) -> Self {
        self.pin = pin;
        self
    }

    pub(crate) fn drag_start(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.drag_start = Some(Box::new(handler));
        self
    }

    pub(crate) fn cover(mut self, cover: Option<String>) -> Self {
        self.cover = cover;
        self
    }

    pub(crate) fn fallback(mut self, icon: impl Into<SharedString>) -> Self {
        self.fallback = Some(icon.into());
        self
    }

    pub(crate) fn accent(mut self) -> Self {
        self.accent = true;
        self
    }

    pub(crate) fn eyebrow(mut self, eyebrow: impl Into<SharedString>) -> Self {
        self.eyebrow = Some(eyebrow.into());
        self
    }

    pub(crate) fn meta(mut self, meta: impl IntoElement) -> Self {
        self.meta = Some(meta.into_any_element());
        self
    }

    pub(crate) fn actions(mut self, actions: impl IntoElement) -> Self {
        self.actions = Some(actions.into_any_element());
        self
    }

    pub(crate) fn circle(mut self) -> Self {
        self.circle = true;
        self
    }

    pub(crate) fn explicit(mut self, explicit: bool) -> Self {
        self.explicit = explicit;
        self
    }
}

impl RenderOnce for PageHero {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = *cx.theme();
        if self.stacked {
            return self.render_stacked(cx).into_any_element();
        }
        if let Some(gutter) = self.immersive.filter(|_| self.cover.is_some()) {
            return self.render_immersive(gutter, cx).into_any_element();
        }

        let art = theme.metrics.cover;
        let drag_start = self.drag_start.map(Rc::from);
        let starter = drag_start.clone();

        div()
            .id(self.id)
            .when_some(self.pin, |hero, pin| hero.pin(pin))
            .flex()
            .flex_none()
            .items_end()
            .gap_5()
            .pb_6()
            .child(
                div()
                    .flex_none()
                    .when_some(starter, |this, drag_start: Rc<DragStart>| {
                        this.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                            drag_start(event, window, cx)
                        })
                    })
                    .child(
                        Artwork::new(self.cover)
                            .size(art)
                            .corner_radius(theme.radius * 1.5)
                            .when(self.circle, Artwork::circle)
                            .when_some(self.fallback, Artwork::fallback)
                            .when(self.accent, Artwork::accent),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h(art)
                    .justify_end()
                    .gap_2()
                    .line_height(relative(LEADING))
                    .children(self.eyebrow.map(|eyebrow| eyebrow_label(eyebrow, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .min_w_0()
                            .text_size(theme.text(Text::Display))
                            .font_weight(FontWeight::BOLD)
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when_some(drag_start, |this, drag_start: Rc<DragStart>| {
                                        this.on_mouse_down(
                                            MouseButton::Right,
                                            move |event, window, cx| drag_start(event, window, cx),
                                        )
                                    })
                                    .child(self.title),
                            )
                            .when(self.explicit, |this| {
                                this.child(div().flex_none().child(ExplicitBadge::new()))
                            }),
                    )
                    .children(self.meta)
                    .children(self.actions.map(|actions| div().pt_1().child(actions))),
            )
            .into_any_element()
    }
}

impl PageHero {
    fn render_immersive(self, gutter: gpui::Pixels, cx: &App) -> impl IntoElement {
        let theme = *cx.theme();
        let fade = gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(theme.background.opacity(0.), 0.35),
            gpui::linear_color_stop(theme.background, 1.),
        );

        div()
            .id(self.id)
            .when_some(self.pin, |hero, pin| hero.pin(pin))
            .relative()
            .w_full()
            .h(theme.zoomed(520.))
            .overflow_hidden()
            .child(
                Artwork::new(self.cover)
                    .size(theme.zoomed(1600.))
                    .corner_radius(gpui::Pixels::ZERO)
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h_full(),
            )
            .child(div().absolute().inset_0().bg(fade))
            .child(
                div()
                    .absolute()
                    .left(gutter)
                    .right(gutter)
                    .bottom(theme.zoomed(24.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(theme.zoomed(36.))
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(self.title),
                    )
                    .children(self.meta)
                    .children(self.actions.map(|actions| div().pt_2().child(actions))),
            )
    }

    fn render_stacked(self, cx: &App) -> impl IntoElement {
        let theme = *cx.theme();
        let drag_start = self.drag_start.map(Rc::from);
        let starter = drag_start.clone();

        div()
            .id(self.id)
            .when_some(self.pin, |hero, pin| hero.pin(pin))
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .text_center()
            .child(
                div()
                    .flex_none()
                    .mb(theme.zoomed(16.))
                    .when_some(starter, |this, drag_start: Rc<DragStart>| {
                        this.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                            drag_start(event, window, cx)
                        })
                    })
                    .child(
                        Artwork::new(self.cover)
                            .size(theme.zoomed(264.))
                            .corner_radius(theme.zoomed(8.))
                            .when(self.circle, Artwork::circle)
                            .when_some(self.fallback, Artwork::fallback)
                            .when(self.accent, Artwork::accent),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .text_size(theme.zoomed(28.))
                    .line_height(relative(1.2))
                    .font_weight(FontWeight::BOLD)
                    .when_some(drag_start, |this, drag_start: Rc<DragStart>| {
                        this.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                            drag_start(event, window, cx)
                        })
                    })
                    .child(self.title),
            )
            .children(self.eyebrow.map(|eyebrow| {
                div()
                    .mt(theme.zoomed(8.))
                    .text_size(theme.zoomed(16.))
                    .text_color(theme.muted_foreground)
                    .child(eyebrow)
            }))
            .children(self.meta.map(|meta| {
                div()
                    .flex()
                    .justify_center()
                    .w_full()
                    .text_size(theme.zoomed(16.))
                    .child(meta)
            }))
            .children(self.actions.map(|actions| {
                div()
                    .flex()
                    .justify_center()
                    .mt(theme.zoomed(16.))
                    .h(theme.zoomed(64.))
                    .items_center()
                    .child(actions)
            }))
    }
}

fn eyebrow_label(label: SharedString, cx: &App) -> Div {
    let theme = cx.theme();

    div()
        .text_size(theme.text(Text::Small))
        .text_color(theme.muted_foreground)
        .font_weight(FontWeight::SEMIBOLD)
        .child(upper(label))
}

/// A 40 px round header button, like YouTube Music's save and menu buttons.
pub(crate) fn round_button(button: Button, theme: &ui::Theme) -> Button {
    button
        .size(theme.zoomed(40.))
        .icon_size(theme.zoomed(20.))
        .px_0()
        .rounded_full()
}
