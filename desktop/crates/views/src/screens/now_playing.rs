//! YouTube Music's now playing page: the big cover on the left and a panel with Up next,
//! Lyrics and Related on the right, inside the shell so the top bar and player bar stay.

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Render, SharedString, Window, div, px};
use i18n::t;
use state::{Playback, Queue, SideTab};
use ui::{ActiveTheme as _, Artwork, Text};

use crate::chrome::Aside;

/// The panel's width range and the page's padding, as on YouTube Music's player page.
const PANEL_MIN: Pixels = px(360.);
const PANEL_MAX: Pixels = px(560.);
const PAGE_PAD: Pixels = px(48.);
/// Room kept under the tab bar for the panel's own header.
const TABS: Pixels = px(48.);
/// The size of a Related row's cover.
const ROW_COVER: Pixels = px(48.);
const SIDEBAR: Pixels = px(240.);
const COVER_MIN: Pixels = px(160.);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    UpNext,
    Lyrics,
    Related,
}

pub(crate) struct NowPlayingView {
    playback: Entity<Playback>,
    queue: Entity<Queue>,
    aside: Entity<Aside>,
    tab: Tab,
}

impl NowPlayingView {
    pub(crate) fn new(
        playback: Entity<Playback>,
        queue: Entity<Queue>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&playback, |_, _, cx| cx.notify()).detach();
        cx.observe(&queue, |_, _, cx| cx.notify()).detach();
        let aside = cx.new(|cx| Aside::new(queue.clone(), playback.clone(), SideTab::Queue, cx));
        aside.update(cx, |aside, _| aside.strip());
        Self {
            playback,
            queue,
            aside,
            tab: Tab::UpNext,
        }
    }

    fn select(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        let side = match tab {
            Tab::Lyrics => Some(SideTab::Lyrics),
            Tab::UpNext => Some(SideTab::Queue),
            Tab::Related => None,
        };
        if let Some(side) = side {
            self.aside.update(cx, |aside, cx| aside.show(side, cx));
        }
        cx.notify();
    }

    /// The tracks YouTube Music would call related: the radio's similar tracks.
    fn related(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let similar: Vec<music::Track> = self.queue.read(cx).similar().cloned().collect();
        div()
            .id("now-playing-related")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_1()
            .when(similar.is_empty(), |this| {
                this.child(
                    div()
                        .p_4()
                        .text_color(theme.muted_foreground)
                        .child(t!("queue-empty")),
                )
            })
            .children(similar.into_iter().enumerate().map(|(index, track)| {
                let playback = self.playback.clone();
                div()
                    .id(("related", index))
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.secondary))
                    .on_click(move |_, _, cx| {
                        playback.update(cx, |playback, cx| playback.play_similar(index, cx))
                    })
                    .child(Artwork::new(track.cover.clone()).size(ROW_COVER))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .child(SharedString::from(track.name.clone())),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(theme.text(Text::Small))
                                    .text_color(theme.muted_foreground)
                                    .child(SharedString::from(track.artists.clone())),
                            ),
                    )
            }))
    }
}

impl Render for NowPlayingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let viewport = window.viewport_size();
        let panel = (viewport.width * 0.36).clamp(PANEL_MIN, PANEL_MAX);
        // shortcut: the sidebar is taken as its default width, read Chrome's left width if it drifts.
        let side = (viewport.width - panel - SIDEBAR - PAGE_PAD * 3.)
            .min(viewport.height * 0.55)
            .max(COVER_MIN);
        let track = self.playback.read(cx).track().cloned();
        let cover = track.as_ref().and_then(|track| track.cover.clone());
        let tab = self.tab;
        let tabs = [
            (Tab::UpNext, "side-tab-up-next"),
            (Tab::Lyrics, "side-tab-lyrics"),
            (Tab::Related, "side-tab-related"),
        ];

        div()
            .flex()
            .size_full()
            .gap(PAGE_PAD)
            .p(PAGE_PAD)
            .bg(theme.background)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .child(
                        Artwork::new(cover)
                            .size(side)
                            .corner_radius(theme.radius * 1.5),
                    )
                    .when_some(track, |this, track| {
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(theme.text(Text::Large))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(SharedString::from(track.name)),
                                )
                                .child(
                                    div()
                                        .text_color(theme.muted_foreground)
                                        .child(SharedString::from(track.artists)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(panel)
                    .min_h_0()
                    // YouTube Music's tabs: uppercase labels across the panel, the chosen one underlined
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .h(TABS)
                            .border_b_1()
                            .border_color(theme.border)
                            .children(tabs.into_iter().map(|(which, key)| {
                                let chosen = tab == which;
                                div()
                                    .id(key)
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(theme.text(Text::Small))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(match chosen {
                                        true => theme.foreground,
                                        false => theme.muted_foreground,
                                    })
                                    .hover(|this| this.text_color(theme.foreground))
                                    .when(chosen, |this| {
                                        this.border_b_2().border_color(theme.foreground)
                                    })
                                    .child(SharedString::from(
                                        i18n::lookup(key, None).to_uppercase(),
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select(which, cx)
                                    }))
                            })),
                    )
                    .child(match tab {
                        Tab::Related => self.related(cx).into_any_element(),
                        _ => div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .child(self.aside.clone())
                            .into_any_element(),
                    }),
            )
    }
}
