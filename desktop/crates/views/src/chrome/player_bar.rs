use router::{Destination, Link, navigate};
use std::time::Duration;
use ui::ActiveTheme as _;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Render, ScrollWheelEvent, SharedString,
};
use gpui::{Window, div, px};
use i18n::t;
use input::{ToggleLyrics, ToggleQueue};
use state::{AppSettings, Connect, ConnectCommand, ConnectLink, Playback, Queue, SideTab, Sonora};
use ui::{
    Artwork, Button, ExplicitBadge, InlineLink, InlineLinks, Menu, MenuItem, Popup, Room,
    Scrollbar, Scrubber, ScrubberState, clock, tabular,
};

use crate::chrome::SidebarRight;
use crate::shared::menus::ItemMenu;
use crate::shared::transport::{
    NOTCH, bar_transport, like, moved, percent, repeat, shuffle, transport, volume_icon,
};

const SEEK_MAX: f32 = 560.;
/// The width of YouTube Music's left and right control blocks.
const BLOCK: f32 = 328.;
const VOLUME_WIDTH: f32 = 110.;
const VOLUME_TIGHT: f32 = 72.;
const CLOCK_SHORT: f32 = 3.4;
const CLOCK_LONG: f32 = 5.4;
/// How far the progress line sits above the bar, so its middle lands on the bar's top edge.
const LINE_LIFT: Pixels = px(8.);

pub(crate) struct PlayerBar {
    connect: Entity<Connect>,
    devices_at: Option<Point<Pixels>>,
    playback: Entity<Playback>,
    queue: Entity<Queue>,
    settings: Entity<AppSettings>,
    track_menu: ItemMenu,
    context_menu: Option<(music::Track, Point<Pixels>)>,
    seek: ScrubberState,
    volume: ScrubberState,
    pending: Option<f32>,
    over_seek: Option<f32>,
    over_volume: Option<f32>,
    volume_held: bool,
    muted: Option<f32>,
}

impl PlayerBar {
    pub fn new(playback: Entity<Playback>, queue: Entity<Queue>, cx: &mut Context<Self>) -> Self {
        let connect = Sonora::global(cx).connect.clone();
        cx.observe(&connect, |_, _, cx| cx.notify()).detach();
        let library = Sonora::global(cx).library.clone();
        let settings = Sonora::global(cx).settings.clone();
        cx.observe(&playback, |_, _, cx| cx.notify()).detach();
        cx.observe(&queue, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe(&Sonora::global(cx).downloads.clone(), |_, _, cx| {
            cx.notify()
        })
        .detach();
        cx.observe(&Sonora::global(cx).vault.clone(), |_, _, cx| cx.notify())
            .detach();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        cx.observe(&Sonora::global(cx).together.clone(), |_, _, cx| cx.notify())
            .detach();
        cx.observe(&router::trail(cx), |_, _, cx| cx.notify())
            .detach();

        let me = cx.entity_id();
        let playlist_scrollbar = cx.new(|_| Scrollbar::inset().watching(me));

        Self {
            connect,
            devices_at: None,
            playback,
            queue,
            settings,
            track_menu: ItemMenu::new(playlist_scrollbar, cx),
            context_menu: None,
            seek: ScrubberState::new("seek"),
            volume: ScrubberState::new("volume"),
            pending: None,
            over_seek: None,
            over_volume: None,
            volume_held: false,
            muted: None,
        }
    }

    fn device_button(&self, cx: &Context<Self>) -> Button {
        Button::new("connect-devices")
            .ghost()
            .small()
            .icon("icons/link.svg")
            .tooltip_above("connect-title")
            .selected(self.devices_at.is_some())
            // orange while another device plays and this bar mirrors it, white otherwise
            .when(self.remote(cx).is_some(), |button| {
                button.tint(CONNECT_ORANGE)
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.context_menu = None;
                this.devices_at = match this.devices_at {
                    Some(_) => None,
                    None => Some(window.mouse_position()),
                };
                cx.notify();
            }))
    }

    fn remote<'a>(&self, cx: &'a gpui::App) -> Option<&'a state::RemoteState> {
        let connect = self.connect.read(cx);
        connect.active()?;
        connect.state().filter(|remote| {
            connect
                .active()
                .is_some_and(|device| device.id == remote.from)
        })
    }

    fn send_remote(&self, command: ConnectCommand, cx: &mut Context<Self>) -> bool {
        let Some(to) = self.remote(cx).map(|remote| remote.from.clone()) else {
            return false;
        };
        self.connect
            .update(cx, |connect, cx| connect.command(&to, command, cx));
        true
    }

    fn remote_transport(&self, playing: bool, cx: &Context<Self>) -> impl IntoElement {
        let control = |id, icon, hint, command: ConnectCommand| {
            Button::new(id)
                .ghost()
                .icon(icon)
                .tooltip_above(hint)
                .rounded_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send_remote(command.clone(), cx);
                }))
        };
        let (icon, hint, command) = match playing {
            true => (
                "icons/pause-filled.svg",
                "play-pause",
                ConnectCommand::Pause,
            ),
            false => ("icons/play-filled.svg", "play-resume", ConnectCommand::Play),
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(control(
                "connect-previous",
                "icons/skip-back.svg",
                "player-previous",
                ConnectCommand::Previous,
            ))
            .child(control("connect-toggle", icon, hint, command))
            .child(control(
                "connect-next",
                "icons/skip-forward.svg",
                "player-next",
                ConnectCommand::Next,
            ))
    }

    fn device_menu(&self, at: Point<Pixels>, cx: &Context<Self>) -> Popup {
        let connect = self.connect.read(cx);
        let active = connect.active().map(|device| device.id.as_str());
        let mine = connect.this_device();
        let mut menu = Menu::new("connect-list").header(t!("connect-title"));
        if connect.link() != &ConnectLink::Online {
            menu = menu.item(MenuItem::new("offline", t!("connect-offline")).disabled());
        }
        if let Some(error) = connect.error() {
            menu = menu.item(MenuItem::new("connect-error", error.to_owned()).disabled());
        }
        for (index, device) in connect.devices().iter().enumerate() {
            let this_device = device.id == mine;
            let playing_here = active == Some(device.id.as_str());
            let label = match this_device {
                true => t!("connect-this-device"),
                false => device.name.clone().into(),
            };
            let id = device.id.clone();
            let mut row = MenuItem::new(index, label).checked(playing_here);
            if !playing_here && device.can_play && (active.is_some() || connect.state().is_some()) {
                row = row.detail(t!("connect-transfer"));
            }
            if playing_here || !device.can_play || (active.is_none() && connect.state().is_none()) {
                row = row.disabled();
            } else {
                row = row.on_click(cx.listener(move |this, _, _, cx| {
                    this.connect
                        .update(cx, |connect, cx| connect.transfer(&id, cx));
                }));
            }
            menu = menu.item(row);
        }
        if let Some(remote) = self.remote(cx) {
            menu = menu
                .item(MenuItem::separator("remote-queue-divider"))
                .item(MenuItem::new("remote-track", remote.track.title.clone()).disabled());
            if let Some((tracks, current)) = connect.remote_queue() {
                menu = menu.items(tracks.iter().enumerate().skip(current + 1).take(8).map(
                    |(index, track)| {
                        MenuItem::new(("remote-track", index), track.title.clone()).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.send_remote(ConnectCommand::Index(index), cx);
                            }),
                        )
                    },
                ));
            }
        }
        Popup::new(at, menu).on_close(cx.listener(|this, _, _, cx| {
            this.devices_at = None;
            cx.notify();
        }))
    }

    fn open_context_menu(
        &mut self,
        track: music::Track,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.track_menu.reset(cx);
        self.context_menu = Some((track, position));
        cx.notify();
    }

    fn commit_seek(&mut self, cx: &mut Context<Self>) {
        let Some(fraction) = self.pending.take() else {
            return;
        };
        if let Some(remote) = self.remote(cx) {
            let length = Duration::from_secs(remote.track.duration);
            self.send_remote(ConnectCommand::Seek(length.mul_f32(fraction)), cx);
        } else {
            self.playback
                .update(cx, |playback, cx| playback.seek_fraction(fraction, cx));
        }
    }

    fn hover(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let pad = cx.theme().metrics.pad;
        let seek = self.seek.hovered(event.position, pad);
        let volume = self.volume.hovered(event.position, pad);

        if moved(self.over_seek, seek) || moved(self.over_volume, volume) {
            self.over_seek = seek;
            self.over_volume = volume;
            cx.notify();
        }
    }

    fn turn_volume(
        &mut self,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A zoom holds the wheel, so it passes through to the root.
        if event.modifiers.control {
            return;
        }
        let delta = event.delta.pixel_delta(window.line_height()).y;
        if delta == Pixels::ZERO {
            return;
        }
        cx.stop_propagation();

        let notch = match delta > Pixels::ZERO {
            true => NOTCH,
            false => -NOTCH,
        };
        let level = (self.volume_level(cx) + notch).clamp(0., 1.);
        self.muted = None;
        self.set_volume(level, cx);
    }

    fn volume_level(&self, cx: &gpui::App) -> f32 {
        self.remote(cx).map_or_else(
            || self.playback.read(cx).volume(),
            |remote| f32::from(remote.volume) / 100.,
        )
    }

    fn set_volume(&self, level: f32, cx: &mut Context<Self>) {
        if !self.send_remote(ConnectCommand::Volume(level), cx) {
            self.playback
                .update(cx, |playback, cx| playback.set_volume(level, cx));
        }
    }

    fn sound(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let empty = theme.muted_foreground.opacity(0.3);
        let level = self.volume_level(cx);
        let showing = self.over_volume.is_some() || self.volume_held;
        let bubble = showing.then(|| (level, percent(level)));
        let restore = self.muted.unwrap_or(0.7);

        // YouTube Music keeps the slider's room but shows it only while the pointer is over
        // the volume control
        div()
            .group("player-sound")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .on_scroll_wheel(cx.listener(Self::turn_volume))
            .child(
                Button::new("volume")
                    .ghost()
                    .small()
                    .icon(volume_icon(level))
                    .tooltip_above(match level <= 0.001 {
                        true => "player-unmute",
                        false => "player-mute",
                    })
                    .tint(theme.muted_foreground)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let wanted = match level <= 0.001 {
                            true => restore,
                            false => 0.,
                        };
                        this.muted = match wanted {
                            0. => Some(level),
                            _ => None,
                        };
                        this.set_volume(wanted, cx);
                    })),
            )
            .child(
                div()
                    .w(width)
                    .flex_none()
                    .when(!showing, |this| {
                        this.invisible()
                            .group_hover("player-sound", |style| style.visible())
                    })
                    .child(
                        Scrubber::new(&self.volume, level)
                            .colors(theme.progress_bar, empty, theme.foreground)
                            .when_some(bubble, |this, (at, text)| this.bubble(at, text))
                            .on_move(cx.listener(|this, fraction: &f32, _, cx| {
                                let level = *fraction;
                                this.volume_held = true;
                                this.muted = None;
                                this.set_volume(level, cx);
                            }))
                            .on_release(cx.listener(|this, _: &MouseUpEvent, _, cx| {
                                this.volume_held = false;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn side_buttons(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = *cx.theme();
        let (open, tab) = {
            let settings = self.settings.read(cx);
            (settings.sidebar_right_open(), settings.sidebar_right_tab())
        };

        let button = move |id: &'static str, icon: &'static str, hint: &'static str, side| {
            let showing = open && tab == side;

            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .tooltip_above(hint)
                .selected(showing)
                .tint(match showing {
                    true => theme.foreground,
                    false => theme.muted_foreground,
                })
                .on_click(move |_, window, cx| {
                    let action: Box<dyn gpui::Action> = match side {
                        SideTab::Queue => Box::new(ToggleQueue),
                        SideTab::Lyrics => Box::new(ToggleLyrics),
                    };
                    window.dispatch_action(action, cx);
                })
        };

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(button(
                "player-lyrics",
                "icons/mic-vocal.svg",
                "lyrics-title",
                SideTab::Lyrics,
            ))
            .child(button(
                "player-queue",
                "icons/list-music.svg",
                "queue-title",
                SideTab::Queue,
            ))
            .into_any_element()
    }

    /// Opens YouTube Music's now playing page, or goes back from it.
    fn fullscreen_button(&self, cx: &Context<Self>) -> Button {
        let open = router::trail(cx).read(cx).current() == Destination::NowPlaying;
        Button::new("toggle-fullscreen")
            .ghost()
            .small()
            .icon(match open {
                true => "icons/chevron-down.svg",
                false => "icons/chevron-up.svg",
            })
            .icon_large()
            .tooltip_above(match open {
                true => "player-collapse",
                false => "player-expand",
            })
            .on_click(move |_, _, cx| match open {
                true => router::back(cx),
                false => navigate(Destination::NowPlaying, cx),
            })
    }

    /// Opens the Listen Together dialog, lit while this window is in a room.
    fn together_button(&self, cx: &Context<Self>) -> Button {
        let theme = cx.theme();
        let joined = matches!(
            Sonora::global(cx).together.read(cx).room(),
            state::TogetherRoom::In { .. }
        );
        Button::new("player-together")
            .ghost()
            .small()
            .icon("icons/radio.svg")
            .tooltip_above("together-title")
            .selected(joined)
            .tint(match joined {
                true => theme.progress_bar,
                false => theme.muted_foreground,
            })
            .on_click(|_, window, cx| crate::chrome::together::TogetherDialog::open(window, cx))
    }

    /// Shown only while downloads run: YouTube Music has no Downloading tab, so progress
    /// lives here and opens the download queue.
    fn downloads_button(&self, cx: &Context<Self>) -> Option<Button> {
        Sonora::global(cx).downloads.read(cx).active().then(|| {
            Button::new("player-downloads")
                .ghost()
                .small()
                .icon("icons/download.svg")
                .tint(cx.theme().progress_bar)
                .tooltip_above("nav-downloads")
                .on_click(|_, _, cx| navigate(Destination::Downloading, cx))
        })
    }

    /// Downloads the current song and shows the same transfer ring as the track table.
    fn track_download(&self, track: &music::Track, cx: &gpui::App) -> Option<AnyElement> {
        let id = track.id.as_deref()?;
        let app = Sonora::global(cx);
        if music::is_local_id(id)
            || !track.playable
            || !app.session.read(cx).capabilities().downloads
        {
            return None;
        }
        if let Some(progress) = app.downloads.read(cx).progress(id) {
            return Some(
                div()
                    .flex_none()
                    .child(crate::shared::tracks::download_ring(
                        Some(progress),
                        false,
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        if app.vault.read(cx).file(id, cx).is_some() {
            return Some(
                Button::new("player-track-downloaded")
                    .ghost()
                    .small()
                    .icon("icons/circle-check.svg")
                    .tooltip_above("nav-downloads")
                    .on_click(|_, _, cx| navigate(Destination::Downloading, cx))
                    .into_any_element(),
            );
        }
        let track = track.clone();
        let vault = app.vault.clone();
        Some(
            Button::new("player-download-track")
                .ghost()
                .small()
                .icon("icons/download.svg")
                .tooltip_above("menu-download")
                .on_click(move |_, _, cx| {
                    vault.update(cx, |vault, cx| vault.download(vec![track.clone()], cx))
                })
                .into_any_element(),
        )
    }

    fn now_playing(&self, room: bool, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        // YouTube Music: a 40 px thumbnail, then a 16 px title over a 16 px byline
        let artwork = ui::snapped(theme.zoomed(40.), window);
        let artists = theme.zoomed(16.);
        let track = self.playback.read(cx).track().cloned();
        let cover = track.as_ref().and_then(|track| track.cover.clone());
        let explicit = track.as_ref().is_some_and(|track| track.explicit);
        let like = like(track.clone(), cx);
        let download = track
            .as_ref()
            .and_then(|track| self.track_download(track, cx));

        div()
            .flex()
            .items_center()
            .gap_3()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id("now-playing-artwork")
                    .when_some(
                        track.as_ref().and_then(|track| track.album_id.clone()),
                        |this, album| this.link(Destination::Album(album.into())),
                    )
                    .when_some(track.clone(), |this, context| {
                        this.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                window.prevent_default();
                                this.open_context_menu(context.clone(), event.position, cx);
                            }),
                        )
                    })
                    .child(Artwork::new(cover).size(artwork)),
            )
            .when(room, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .min_w_0()
                                .items_center()
                                .gap_1()
                                .text_size(theme.zoomed(16.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(match &track {
                                    Some(track) => {
                                        let context_track = track.clone();
                                        div()
                                            .id("now-playing-track")
                                            .when_some(track.album_id.clone(), |this, album_id| {
                                                this.hover(|style| style.underline())
                                                    .link(Destination::Album(album_id.into()))
                                            })
                                            .on_mouse_down(
                                                MouseButton::Right,
                                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                                    window.prevent_default();
                                                    this.open_context_menu(
                                                        context_track.clone(),
                                                        event.position,
                                                        cx,
                                                    );
                                                }),
                                            )
                                            .child(SharedString::from(track.name.clone()))
                                            .min_w_0()
                                            .truncate()
                                    }
                                    None => div()
                                        .id("now-playing-album")
                                        .child(t!("player-nothing-playing"))
                                        .min_w_0()
                                        .text_color(muted)
                                        .truncate(),
                                })
                                .when(explicit, |this| {
                                    this.child(div().flex_none().child(ExplicitBadge::new()))
                                })
                                .child(like)
                                .children(download),
                        )
                        .when_some(track.clone(), |this, track| {
                            this.child(
                                InlineLinks::new(
                                    "now-playing-artist",
                                    track.artist_refs.into_iter().map(|artist| {
                                        InlineLink::new(artist.name, artist.id.map(Into::into))
                                    }),
                                    track.artists,
                                    muted,
                                )
                                .text_size(artists)
                                .truncate()
                                .on_click(|id, cx| {
                                    navigate(Destination::Artist(id), cx);
                                }),
                            )
                        }),
                )
            })
    }
}

impl PlayerBar {
    pub(crate) fn height(window: &Window, cx: &gpui::App) -> Pixels {
        let theme = *cx.theme();
        match !Room::of(window.viewport_size().width).fits(Room::Roomy) {
            true => ui::snapped(theme.metrics.player_bar + theme.metrics.pad * 3., window),
            false => ui::snapped(theme.metrics.player_bar, window),
        }
    }
}

impl Render for PlayerBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let empty = muted.opacity(0.3);
        let span = Room::of(window.viewport_size().width);
        let stacked = !span.fits(Room::Roomy);
        let height = Self::height(window, cx);
        let clock_text = theme.text(ui::Text::Tiny);

        let show_track = span.fits(Room::Snug);
        let sides = match SidebarRight::available(window) {
            true => Some(self.side_buttons(cx)),
            false => None,
        };

        let playback = self.playback.read(cx);
        let remote = self.remote(cx);
        let (elapsed, total, seekable) = match remote {
            Some(remote) => (
                self.connect.read(cx).position().unwrap_or_default(),
                Duration::from_secs(remote.track.duration),
                remote.track.duration > 0,
            ),
            None => (
                playback.position(),
                playback
                    .track()
                    .map(|track| track.duration)
                    .unwrap_or_default(),
                playback.track().is_some(),
            ),
        };
        let progress = self.pending.unwrap_or_else(|| match remote {
            Some(_) if !total.is_zero() => {
                (elapsed.as_secs_f32() / total.as_secs_f32()).clamp(0., 1.)
            }
            Some(_) => 0.,
            None => playback.progress(),
        });
        let remote_playing = remote.map(|remote| remote.playing);
        let track_view = match remote {
            Some(remote) => div()
                .min_w_0()
                .flex_1()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    Artwork::new(remote.track.cover.clone())
                        .size(ui::snapped(theme.zoomed(40.), window)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(remote.track.title.clone()))
                        .child(div().truncate().text_color(muted).child(format!(
                            "{} · {}",
                            remote.track.artist,
                            t!(
                                "connect-playing-on",
                                device = self
                                    .connect
                                    .read(cx)
                                    .active()
                                    .map(|d| d.name.as_str())
                                    .unwrap_or_default()
                            )
                        ))),
                )
                .into_any_element(),
            None => self.now_playing(show_track, window, cx).into_any_element(),
        };
        let clock_width = clock_text
            * match total.as_secs() >= 3600 {
                true => CLOCK_LONG,
                false => CLOCK_SHORT,
            };

        let seek_bubble = self
            .over_seek
            .or(self.pending)
            .map(|at| (at, clock(total.mul_f32(at))));

        let clock_label = |value: Duration, align_end: bool| {
            div()
                .child(clock(value))
                .w(clock_width)
                .flex_none()
                .whitespace_nowrap()
                .text_size(clock_text)
                .font_features(tabular())
                .text_color(muted)
                .when_else(align_end, |this| this.text_right(), |this| this.text_left())
        };

        // YouTube Music's thin progress line across the whole top edge of the bar.
        // the knob shows only while the line is hovered or dragged, as in YouTube Music
        let knob = match self.over_seek.is_some() || self.pending.is_some() {
            true => theme.foreground,
            false => gpui::transparent_black(),
        };
        let line = Scrubber::new(&self.seek, progress)
            .colors(theme.progress_bar, empty, knob)
            .enabled(seekable)
            .when_some(seek_bubble.clone(), |this, (at, text)| {
                this.bubble(at, text)
            })
            .on_move(cx.listener(|this, fraction: &f32, _, cx| {
                this.pending = Some(*fraction);
                cx.notify();
            }))
            .on_release(cx.listener(|this, _: &MouseUpEvent, _, cx| this.commit_seek(cx)));
        let times = div()
            .flex_none()
            .whitespace_nowrap()
            .text_size(theme.zoomed(12.))
            .font_features(tabular())
            .text_color(muted)
            .child(format!("{} / {}", clock(elapsed), clock(total)));

        let seek = div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(clock_label(elapsed, true))
            .child(
                div().flex_1().min_w_0().child(
                    Scrubber::new(&self.seek, progress)
                        .colors(theme.progress_bar, empty, theme.foreground)
                        .enabled(seekable)
                        .when_some(seek_bubble, |this, (at, text)| this.bubble(at, text))
                        .on_move(cx.listener(|this, fraction: &f32, _, cx| {
                            this.pending = Some(*fraction);
                            cx.notify();
                        }))
                        .on_release(
                            cx.listener(|this, _: &MouseUpEvent, _, cx| this.commit_seek(cx)),
                        ),
                ),
            )
            .child(clock_label(total, false))
            .into_any_element();

        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let radius = crate::chrome::window_radius(self.settings.read(cx), cx, window);
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let radius: Option<Pixels> = None;

        let base = div()
            .flex()
            .w_full()
            .h(height)
            .flex_none()
            .px_5()
            .when(stacked, |this| this.py_2())
            .when_some(radius, |this, radius| this.rounded_b(radius))
            .when(!theme.transparent, |this| this.bg(theme.secondary))
            .border_t_1()
            .border_color(theme.border)
            .on_mouse_move(cx.listener(Self::hover));

        let context_menu = self.context_menu.clone().map(|(track, position)| {
            Popup::new(position, self.track_menu.for_track(&track, cx)).on_close(cx.listener(
                |this, _, _, cx| {
                    this.context_menu = None;
                    cx.notify();
                },
            ))
        });

        let content = match stacked {
            true => base
                .flex_col()
                .justify_center()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .child(track_view)
                        .child(match remote_playing {
                            Some(playing) => self.remote_transport(playing, cx).into_any_element(),
                            None => {
                                transport(&self.playback, &self.queue, false, cx).into_any_element()
                            }
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .w_full()
                        .child(div().flex_1().min_w_0().child(seek))
                        .children(sides)
                        .child(self.sound(px(VOLUME_TIGHT), cx))
                        .child(self.device_button(cx))
                        .child(self.together_button(cx))
                        .child(self.fullscreen_button(cx)),
                ),
            // YouTube Music: progress line on top, a 328 px left block with the transport and
            // the time, the track in the middle, then volume, panels, repeat, shuffle and expand.
            // The room after the volume is kept for the device picker.
            false => base
                .relative()
                .items_center()
                .gap_4()
                .pl_2()
                .pr_4()
                .border_t_0()
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(-LINE_LIFT)
                        .child(line),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_none()
                        .w(theme.zoomed(BLOCK))
                        .min_w_0()
                        .child(match remote_playing {
                            Some(playing) => self.remote_transport(playing, cx).into_any_element(),
                            None => {
                                bar_transport(&self.playback, &self.queue, cx).into_any_element()
                            }
                        })
                        .child(times),
                )
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .flex_1()
                        .min_w_0()
                        .child(div().flex().min_w_0().max_w(px(SEEK_MAX)).child(track_view)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_1()
                        .flex_none()
                        .min_w(theme.zoomed(BLOCK))
                        .child(self.sound(px(VOLUME_WIDTH), cx))
                        .child(self.device_button(cx))
                        .children(self.downloads_button(cx))
                        .child(self.together_button(cx))
                        .children(sides)
                        .child(bar_button(repeat(&self.playback, false, cx), cx))
                        .child(bar_button(shuffle(&self.queue, false, cx), cx))
                        .child(bar_button(self.fullscreen_button(cx), cx)),
                ),
        };

        content
            .when_some(context_menu, |this, menu| this.child(menu))
            .when_some(self.devices_at, |this, at| {
                this.child(self.device_menu(at, cx))
            })
    }
}

/// One of the bar's right-hand toggles at YouTube Music's 40 px with a 24 px glyph.
/// The Connect button's colour while another device is the one playing.
const CONNECT_ORANGE: gpui::Hsla = gpui::Hsla {
    h: 30. / 360.,
    s: 0.95,
    l: 0.55,
    a: 1.,
};

fn bar_button(button: Button, cx: &gpui::App) -> Button {
    let theme = cx.theme();
    button
        .size(theme.zoomed(40.))
        .icon_size(theme.zoomed(24.))
        .rounded_full()
}
