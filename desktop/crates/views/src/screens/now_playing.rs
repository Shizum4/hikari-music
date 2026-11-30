//! YouTube Music's now playing page: the big cover on the left and a panel with Up next,
//! Lyrics and Related on the right, inside the shell so the top bar and player bar stay.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Render, SharedString, Window, div, px};
use i18n::t;
use state::{Playback, PlaybackState, Queue, SideTab, VideoFrames};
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
    ambient: Entity<crate::shared::ambient::Ambient>,
    tab: Tab,
    video_id: Option<String>,
    video_from: Option<(Duration, Instant)>,
    video_task: Option<gpui::Task<()>>,
    video_frame: Option<Arc<gpui::RenderImage>>,
}

impl NowPlayingView {
    pub(crate) fn new(
        playback: Entity<Playback>,
        queue: Entity<Queue>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&playback, |this, _, cx| {
            this.refresh_video(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&router::trail(cx), |this, _, cx| this.refresh_video(cx))
            .detach();
        cx.observe(&queue, |_, _, cx| cx.notify()).detach();
        let connect = state::Sonora::global(cx).connect.clone();
        cx.observe(&connect, |_, _, cx| cx.notify()).detach();
        cx.observe(
            &state::Sonora::global(cx).settings.clone(),
            |this, _, cx| {
                this.refresh_video(cx);
                cx.notify();
            },
        )
        .detach();
        let ambient = cx.new(crate::shared::ambient::Ambient::new);
        let aside = cx.new(|cx| Aside::new(queue.clone(), playback.clone(), SideTab::Queue, cx));
        aside.update(cx, |aside, _| aside.strip());
        Self {
            playback,
            queue,
            aside,
            ambient,
            tab: Tab::UpNext,
            video_id: None,
            video_from: None,
            video_task: None,
            video_frame: None,
        }
    }

    /// Keeps the video on the audio clock when the page, track or playback position changes.
    fn refresh_video(&mut self, cx: &mut Context<Self>) {
        let settings = state::Sonora::global(cx).settings.read(cx);
        let on_page = router::trail(cx).read(cx).current() == router::Destination::NowPlaying;
        let playback = self.playback.read(cx);
        let track = playback
            .track()
            .filter(|_| on_page && settings.play_videos())
            .cloned();
        let playing = *playback.state() == PlaybackState::Playing;
        let position = playback.live_position();
        let id = track.as_ref().and_then(|track| track.id.clone());
        let changed = id != self.video_id;
        if changed {
            self.video_id = id;
            self.video_from = None;
            self.video_task = None;
            if let Some(frame) = self.video_frame.take() {
                cx.drop_image(frame, None);
            }
            cx.notify();
        }
        let Some(track) = track else { return };
        if !playing {
            self.video_task = None;
            self.video_from = None;
            return;
        }
        if self.video_from.is_some_and(|(start, time)| {
            (start + time.elapsed()).abs_diff(position) < Duration::from_secs(2)
        }) {
            return;
        }
        self.video_from = Some((position, Instant::now()));
        let Some(mut stream) = VideoFrames::start(track, position, cx) else {
            return;
        };
        self.video_task = Some(cx.spawn(async move |this, cx| {
            while let Some(frame) = stream.next().await {
                if this
                    .update(cx, |this, cx| {
                        if let Some(old) = this.video_frame.replace(frame) {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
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
        let local = self.playback.read(cx).track();
        let connect = state::Sonora::global(cx).connect.read(cx);
        let remote = connect.state().filter(|remote| {
            connect
                .active()
                .is_some_and(|device| device.id == remote.from)
        });
        let (cover, track) = match remote {
            Some(remote) => (
                remote.track.cover.clone(),
                Some((remote.track.title.clone(), remote.track.artist.clone())),
            ),
            None => local.map_or((None, None), |track| {
                (
                    track.cover.clone(),
                    Some((track.name.clone(), track.artists.clone())),
                )
            }),
        };
        let ambient = remote.is_none()
            && local
                .and_then(|track| track.id.as_deref())
                .is_some_and(|id| {
                    state::Sonora::global(cx)
                        .settings
                        .read(cx)
                        .song_ambience(id)
                });
        let tab = self.tab;
        let tabs = [
            (Tab::UpNext, "side-tab-up-next"),
            (Tab::Lyrics, "side-tab-lyrics"),
            (Tab::Related, "side-tab-related"),
        ];

        div()
            .flex()
            .relative()
            .size_full()
            .gap(PAGE_PAD)
            .p(PAGE_PAD)
            .bg(theme.background)
            .when(ambient, |this| this.child(self.ambient.clone()))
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
                        match self.video_frame.clone().filter(|_| remote.is_none()) {
                            Some(frame) => gpui::img(frame)
                                .w(side)
                                .h(side * (9. / 16.))
                                .rounded(theme.radius)
                                .into_any_element(),
                            None => Artwork::new(cover)
                                .size(side)
                                .corner_radius(theme.radius * 1.5)
                                .into_any_element(),
                        },
                    )
                    .when_some(track, |this, (title, artist)| {
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(theme.text(Text::Large))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(SharedString::from(title)),
                                )
                                .child(
                                    div()
                                        .text_color(theme.muted_foreground)
                                        .child(SharedString::from(artist)),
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
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.select(which, cx)),
                                    )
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
