use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, Focusable, FontWeight, MouseButton,
    MouseDownEvent, Pixels, Point, Render, ScrollHandle, SharedString, WeakEntity, Window, div,
};
use i18n::t;
use input::SEARCH_CONTEXT;
use music::{Album, GenreItem, Playlist, ReleaseType, SavedArtist, Track};
use router::{Destination, navigate};
use ui::Input;

use crate::chrome::Chrome;
use crate::shared::album_grid::CardGrid;
use crate::shared::menus::{ItemMenu, album_menu, artist_menu, playlist_menu};
use state::{
    AlbumHit, ArtistHit, Genres, Hit, Home, Kind, Network, Playback, PlaylistHit, Search, Sonora,
};
use ui::ActiveTheme as _;
use ui::{
    Activate, Button, Card, Deck, Deselect, Pinnable, Popup, Room, Scrollbar, Scroller, SelectNext,
    SelectPrevious, Text, Theme, VAST, clock, eyebrow, heading, scrolled, snapped, tabular, vacant,
};

use crate::shared::cards;
use crate::shared::cells;
use crate::shared::pins::Pinned as _;
use crate::shared::shelves;
use crate::shared::trouble;

/// Places for the songs beside the top result, clear of the list's own, so their ids differ.
const BESIDE: usize = 10_000;
const ROW_GAP: f32 = 0.25;
const SONGS: &[Kind] = &[Kind::Song];
const ARTISTS: &[Kind] = &[Kind::Artist];
const ALBUMS: &[Kind] = &[Kind::Album];
const PLAYLISTS: &[Kind] = &[Kind::Playlist];
use crate::shared::tracks::{PlaybackStatus, playback_status};

type Play = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

enum Press {
    Song(Box<Track>),
    Artist(String),
    Album(String),
    Playlist(String),
}

#[derive(Clone)]
enum HitMenu {
    Song(Box<Track>),
    Album(AlbumHit),
    Playlist(PlaylistHit),
    Artist(ArtistHit),
}

impl HitMenu {
    fn of(hit: &Hit) -> Option<Self> {
        match hit {
            Hit::Song(track) => Some(Self::Song(Box::new(track.clone()))),
            Hit::Album(album) => Some(Self::Album(album.clone())),
            Hit::Playlist(list) => Some(Self::Playlist(list.clone())),
            Hit::Artist(artist) if artist.id.is_some() => Some(Self::Artist(artist.clone())),
            Hit::Artist(_) => None,
        }
    }
}

/// The one search field, drawn in the top bar on every page as on YouTube Music. Typing in it
/// from another page opens the results.
pub(crate) struct SearchField(pub Entity<Input>);

impl gpui::Global for SearchField {}

impl SearchField {
    pub(crate) fn get(cx: &App) -> Option<Entity<Input>> {
        cx.try_global::<Self>().map(|field| field.0.clone())
    }
}

pub(crate) struct SearchView {
    input: Entity<Input>,
    search: Entity<Search>,
    genres: Entity<Genres>,
    home: Entity<Home>,
    playback: Entity<Playback>,
    playback_status: PlaybackStatus,
    mixed: Entity<Scrollbar>,
    browsing: Entity<Scrollbar>,
    track_menu: ItemMenu,
    context_menu: Option<(HitMenu, Point<Pixels>)>,
    focus: FocusHandle,
    cursor: Option<usize>,
    filter: Option<Kind>,
    lead: Rc<Cell<Pixels>>,
}

impl SearchView {
    pub(crate) fn new(
        search: Entity<Search>,
        genres: Entity<Genres>,
        home: Entity<Home>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&genres, |_, _, cx| cx.notify()).detach();
        genres.update(cx, |genres, cx| genres.load(cx));
        cx.observe(&home, |_, _, cx| cx.notify()).detach();
        let input = cx.new(|cx| {
            Input::new("search-placeholder", cx)
                .icon("icons/search.svg")
                .large()
                .clearable()
        });

        cx.observe(&input, |this, input, cx| {
            let query = input.read(cx).text().to_owned();
            if !query.trim().is_empty()
                && router::trail(cx).read(cx).current() != Destination::Search
            {
                navigate(Destination::Search, cx);
            }
            this.search.update(cx, |search, cx| search.ask(&query, cx));
        })
        .detach();
        cx.set_global(SearchField(input.clone()));

        cx.observe(&search, |this, _, cx| {
            this.track_menu.reset(cx);
            this.context_menu = None;
            this.cursor = None;
            cx.notify();
        })
        .detach();
        let chrome = Chrome::entity(cx);
        cx.observe(&chrome, |_, _, cx| cx.notify()).detach();
        let library = Sonora::global(cx).library.clone();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let current_playback = playback_status(&playback, cx);
        cx.observe(&playback, |this, playback, cx| {
            let current = playback_status(&playback, cx);
            if this.playback_status != current {
                this.playback_status = current;
                cx.notify();
            }
        })
        .detach();

        let asked = input.read(cx).text().to_owned();
        search.update(cx, |search, cx| search.ask(&asked, cx));

        let me = cx.entity_id();
        let playlist_scrollbar = cx.new(|_| Scrollbar::inset().watching(me));

        Self {
            input,
            search,
            genres,
            home,
            playback,
            playback_status: current_playback,
            mixed: cx.new(|_| Scrollbar::new(ScrollHandle::new()).watching(me)),
            browsing: cx.new(|_| Scrollbar::new(ScrollHandle::new()).watching(me)),
            track_menu: ItemMenu::new(playlist_scrollbar, cx),
            context_menu: None,
            focus: cx.focus_handle(),
            cursor: None,
            filter: None,
            lead: Rc::new(Cell::new(Pixels::ZERO)),
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).query().trim().is_empty() {
            return;
        }
        let next = self.cursor.map_or(0, |row| row + 1);
        if next >= self.seats(self.only(), cx).len() {
            return;
        }
        self.cursor = Some(next);
        window.focus(&self.focus, cx);
        self.reveal(window, cx);
        cx.notify();
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.cursor else {
            return;
        };
        if row == 0 {
            self.cursor = None;
            self.input.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        }
        self.cursor = Some(row - 1);
        window.focus(&self.focus, cx);
        self.reveal(window, cx);
        cx.notify();
    }

    fn activate_hit(&mut self, _: &Activate, _: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.cursor else {
            return;
        };
        let seats = self.seats(self.only(), cx);
        let Some(&(at, _)) = seats.get(row) else {
            return;
        };
        let Some(hit) = self.search.read(cx).hits().get(at).cloned() else {
            return;
        };
        match hit {
            Hit::Song(track) => {
                let current = track.id.is_some() && track.id == self.playback_status.0;
                self.playback.update(cx, |playback, cx| match current {
                    true => playback.toggle_play(cx),
                    false => playback.play_radio(&track, cx),
                });
            }
            Hit::Artist(artist) => {
                if let Some(id) = artist.id {
                    navigate(Destination::Artist(id.into()), cx);
                }
            }
            Hit::Album(album) => navigate(Destination::Album(album.id.into()), cx),
            Hit::Playlist(list) => navigate(Destination::Playlist(list.id.into()), cx),
        }
    }

    fn deselect_hit(&mut self, _: &Deselect, window: &mut Window, cx: &mut Context<Self>) {
        if self.cursor.take().is_none() {
            return;
        }
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// The kinds the results list shows: all of them, or the one its chip narrows it to.
    fn only(&self) -> &'static [Kind] {
        match self.filter {
            None => &Kind::ALL,
            Some(Kind::Song) => SONGS,
            Some(Kind::Artist) => ARTISTS,
            Some(Kind::Album) => ALBUMS,
            Some(Kind::Playlist) => PLAYLISTS,
        }
    }

    /// YouTube Music's filter chips over the results. A chip narrows the list to its kind, and
    /// pressing the chosen one again brings every kind back.
    fn chips(&self, cx: &Context<Self>) -> AnyElement {
        const CHIPS: [(Kind, &str, &str); 4] = [
            (Kind::Song, "search-chip-songs", "nav-songs"),
            (Kind::Artist, "search-chip-artists", "nav-artists"),
            (Kind::Album, "search-chip-albums", "nav-albums"),
            (Kind::Playlist, "search-chip-playlists", "nav-playlists"),
        ];
        let theme = *cx.theme();
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(CHIPS.into_iter().map(|(kind, id, key)| {
                let chosen = self.filter == Some(kind);
                let chip = Button::new(id)
                    .label(i18n::lookup(key, None))
                    .rounded_full();
                match chosen {
                    true => chip
                        .fill(theme.foreground, theme.foreground)
                        .tint(theme.background),
                    false => chip.secondary(),
                }
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.filter = (!chosen).then_some(kind);
                    this.cursor = None;
                    this.mixed
                        .read(cx)
                        .scroll()
                        .set_offset(gpui::point(Pixels::ZERO, Pixels::ZERO));
                    cx.notify();
                }))
            }))
            .into_any_element()
    }

    fn reveal(&self, window: &Window, cx: &App) {
        let Some(row) = self.cursor else {
            return;
        };
        let scroll = self.mixed.read(cx).scroll().clone();
        let theme = *cx.theme();
        let height = snapped(theme.metrics.list_row, window);
        let gap = theme.font_size * ROW_GAP;
        let top = (height + gap) * row as f32 + self.lead.get();
        let visible = scroll.bounds().size.height;
        if visible <= Pixels::ZERO {
            return;
        }
        let offset = scroll.offset();
        let shown = -offset.y;
        let delta = if top < shown {
            top - shown
        } else if top + height > shown + visible {
            top + height - (shown + visible)
        } else {
            return;
        };
        scroll.set_offset(gpui::point(offset.x, offset.y - delta));
    }

    fn subtitle(&self, hit: &Hit, place: usize, compact: bool, theme: &Theme) -> AnyElement {
        if let (Hit::Album(album), false) = (hit, compact) {
            return cards::released(
                format!("album-artist-{place}"),
                album.year,
                None,
                &album.artist_refs,
                album.artists.clone(),
                theme,
            )
            .into_any_element();
        }

        let (kind, id, artists, fallback) = match hit {
            Hit::Song(track) => (
                Kind::Song,
                format!("song-artist-{place}"),
                track.artist_refs.clone(),
                track.artists.clone(),
            ),
            Hit::Album(album) => (
                Kind::Album,
                format!("album-artist-{place}"),
                album.artist_refs.clone(),
                album.artists.clone(),
            ),
            Hit::Playlist(list) if !list.owner.is_empty() => (
                Kind::Playlist,
                format!("playlist-owner-{place}"),
                Vec::new(),
                list.owner.clone(),
            ),
            Hit::Artist(_) | Hit::Playlist(_) => {
                return meta(hit, compact).into_any_element();
            }
        };

        let links = cells::artist_links(id, artists, fallback, theme.muted_foreground).truncate();

        match compact {
            true => div()
                .flex()
                .min_w_0()
                .gap_1()
                .child(div().flex_none().child(tag(kind)))
                .child(links)
                .into_any_element(),
            false => links.into_any_element(),
        }
    }

    fn row(
        &self,
        hit: &Hit,
        place: usize,
        compact: bool,
        chosen: bool,
        me: &WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let theme = *cx.theme();
        let meta = self.subtitle(hit, place, compact, &theme);

        let card = match hit {
            Hit::Song(track) => {
                let current = track.id.is_some() && track.id == self.playback_status.0;
                let tint = match current {
                    true => theme.primary,
                    false => theme.foreground,
                };
                Card::new(("song", place), track.name.clone())
                    .cover(track.cover.clone())
                    .tint(tint)
                    .meta(meta)
                    .when(track.explicit, |card| card.explicit())
                    .trailing(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(theme.text(Text::Small))
                            .text_color(theme.muted_foreground)
                            .font_features(tabular())
                            .when(soundcloud_track(track), |label| {
                                label.child("SoundCloud · ")
                            })
                            .child(clock(track.duration)),
                    )
                    .press(pressed(Press::Song(Box::new(track.clone())), me))
            }
            Hit::Artist(artist) => {
                let card = Card::new(("artist", place), artist.name.clone())
                    .cover(artist.cover.clone())
                    .circle()
                    .underline()
                    .meta(meta);
                match &artist.id {
                    Some(id) => card.press(pressed(Press::Artist(id.clone()), me)),
                    None => card,
                }
            }
            Hit::Album(album) => Card::new(("album", place), album.name.clone())
                .cover(album.cover.clone())
                .underline()
                .meta(meta)
                .press(pressed(Press::Album(album.id.clone()), me)),
            Hit::Playlist(list) => Card::new(("playlist", place), list.name.clone())
                .cover(list.cover.clone())
                .underline()
                .meta(meta)
                .press(pressed(Press::Playlist(list.id.clone()), me)),
        };

        card.when_some(self.transport(hit, me, cx), |card, (playing, play)| {
            card.play(playing, play)
        })
        .when_some(hit.pin(), Pinnable::pin)
        .when_some(HitMenu::of(hit), |card, target| card.menu(menu(target, me)))
        .chosen(chosen)
        .into_any_element()
    }

    fn transport(&self, hit: &Hit, me: &WeakEntity<Self>, cx: &App) -> Option<(bool, Play)> {
        let me = me.clone();
        let origin = match hit {
            Hit::Song(track) => {
                let current = track.id.is_some() && track.id == self.playback_status.0;
                let playing = current && self.playback_status.1 == Some(true);
                let track = track.clone();
                let play: Play = Box::new(move |_, _, cx| {
                    me.update(cx, |this, cx| {
                        this.playback.update(cx, |playback, cx| match current {
                            true => playback.toggle_play(cx),
                            false => playback.play_radio(&track, cx),
                        });
                    })
                    .ok();
                });
                return Some((playing, play));
            }
            Hit::Artist(artist) => {
                state::Origin::artist(artist.id.clone()?).named(artist.name.clone())
            }
            Hit::Album(album) => state::Origin::album(album.id.clone()).named(album.name.clone()),
            Hit::Playlist(list) => {
                state::Origin::playlist(list.id.clone()).named(list.name.clone())
            }
        };
        let playing = self.playback.read(cx).playing_from(&origin, cx) == Some(true);
        let play: Play = Box::new(move |_, _, cx| {
            me.update(cx, |this, cx| {
                this.playback
                    .update(cx, |playback, cx| playback.toggle_origin(&origin, cx));
            })
            .ok();
        });

        Some((playing, play))
    }

    /// YouTube Music's top result: the best match as a large card, and beside it, when the
    /// window is wide, the next three songs.
    fn best(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = *cx.theme();
        let hit = self.search.read(cx).best()?;
        let (kind, title, artists, target) = match hit {
            Hit::Song(track) => (
                Kind::Song,
                track.name.clone(),
                track.artist_refs.clone(),
                Some(Press::Song(Box::new(track.clone()))),
            ),
            Hit::Artist(artist) => (
                Kind::Artist,
                artist.name.clone(),
                Vec::new(),
                artist.id.clone().map(Press::Artist),
            ),
            Hit::Album(album) => (
                Kind::Album,
                album.name.clone(),
                album.artist_refs.clone(),
                Some(Press::Album(album.id.clone())),
            ),
            Hit::Playlist(list) => (
                Kind::Playlist,
                list.name.clone(),
                Vec::new(),
                Some(Press::Playlist(list.id.clone())),
            ),
        };

        let me = cx.entity().downgrade();
        let card = Card::new("best", title)
            .art(theme.metrics.cover * 0.6)
            .cover(cover(hit).clone())
            .when(matches!(kind, Kind::Artist), Card::circle)
            .eyebrow(match hit {
                Hit::Song(track) if soundcloud_track(track) => "SoundCloud".into(),
                _ => noun(kind),
            })
            .size(Text::Title)
            .weight(FontWeight::BOLD)
            .bare_meta(
                cells::artist_links(
                    "best-artist-link",
                    artists,
                    meta(hit, false),
                    theme.muted_foreground,
                )
                .text_size(theme.text(Text::Small))
                .truncate(),
            )
            .flat()
            .gap_4()
            .p_3()
            .when_some(self.transport(hit, &me, cx), |card, (playing, play)| {
                card.play(playing, play)
            })
            .when_some(hit.pin(), Pinnable::pin)
            .when_some(target, |card, target| card.press(pressed(target, &me)))
            .when_some(HitMenu::of(hit), |card, target| {
                card.on_mouse_down(MouseButton::Right, menu(target, &me))
            })
            .into_any_element();

        let wide = Chrome::room(window, cx).fits(Room::Wide);
        let songs: Vec<AnyElement> = match wide {
            true => self
                .search
                .read(cx)
                .hits()
                .iter()
                .skip(1)
                .filter(|hit| matches!(hit, Hit::Song(_)))
                .take(3)
                .enumerate()
                .map(|(at, hit)| self.row(hit, BESIDE + at, false, false, &me, cx))
                .collect(),
            false => Vec::new(),
        };

        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_4()
                .rounded(theme.radius)
                .bg(theme.secondary)
                .child(div().flex_1().min_w_0().child(card))
                .when(!songs.is_empty(), |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .p_3()
                            .children(songs),
                    )
                })
                .into_any_element(),
        )
    }

    /// The page search shows in place of its results. Nothing here works without the network,
    /// so the No connection state covers the whole screen the moment it is gone, and a failed
    /// search or a failed browse shows its own reason otherwise. Asking again is the retry,
    /// since neither loader counts a failure as served.
    fn failure(&self, asked: bool, gutter: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        let offline = Network::lost(cx);
        let (id, reason, retry) = match asked {
            true => {
                let reason = match offline {
                    true => None,
                    false => Some(self.search.read(cx).error()?.to_owned()),
                };
                let search = self.search.clone();
                let query = search.read(cx).query().to_owned();
                let retry: Box<dyn Fn(&mut App)> = Box::new(move |cx| {
                    search.update(cx, |search, cx| search.ask(&query, cx));
                });
                ("search-lost", reason, retry)
            }
            false => {
                let reason = match offline {
                    true => None,
                    false => Some(self.genres.read(cx).error()?.to_owned()),
                };
                let genres = self.genres.clone();
                let retry: Box<dyn Fn(&mut App)> = Box::new(move |cx| {
                    genres.update(cx, |genres, cx| genres.load(cx));
                });
                ("search-browse-lost", reason, retry)
            }
        };

        Some(
            trouble::lost(
                id,
                t!("trouble-not-loaded"),
                reason.as_deref(),
                move |_, _, cx| retry(cx),
            )
            .flex_1()
            .min_h_0()
            .px(gutter)
            .into_any_element(),
        )
    }

    fn browse(&self, gutter: Pixels, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let found = self.genres.read(cx).genres();
        // YouTube Music's page gutter
        let pad = Chrome::gutter(window, cx);
        let width = cells::content_width(window, pad * 2., cx);
        let plates = shelves::grid("genre", found, width, window, cx);

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                Scroller::new("search-browse", &self.browsing)
                    .px(gutter)
                    .pb(pad)
                    .when_some(self.new_releases(width, cx), |this, rail| {
                        this.child(div().pb_3().child(rail))
                    })
                    .child(div().child(eyebrow(t!("search-browse"), cx)))
                    .child(plates),
            )
            .into_any_element()
    }

    /// The home feed's albums and singles, newest shelf order kept, so the explore page
    /// opens on releases instead of only genres.
    fn new_releases(&self, width: Pixels, cx: &App) -> Option<AnyElement> {
        const COUNT: usize = 10;
        let albums: Vec<Album> = self
            .home
            .read(cx)
            .sections()
            .iter()
            .flat_map(|section| section.items.iter())
            .filter_map(|item| match item {
                GenreItem::Album(album)
                    if matches!(album.release_type, ReleaseType::Album | ReleaseType::Single) =>
                {
                    Some(album.clone())
                }
                _ => None,
            })
            .take(COUNT)
            .collect();
        if albums.is_empty() {
            return None;
        }
        let tile = CardGrid::layout(width).card;
        let playback = self.playback.clone();

        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(heading(t!("search-new-releases"), cx))
                .child(CardGrid::new(width).children(albums.iter().enumerate().map(
                    |(index, album)| {
                        cards::album_card(("search-new", index), album, &playback, cx)
                            .tile(tile)
                            .flat()
                            .into_any_element()
                    },
                )))
                .into_any_element(),
        )
    }

    fn everything(&self, gutter: Pixels, window: &Window, cx: &Context<Self>) -> AnyElement {
        let lead = match self.filter {
            None => self
                .best(window, cx)
                .map(|best| div().pb_6().child(best).into_any_element()),
            Some(_) => None,
        };

        self.deck(self.only(), gutter, lead, window, cx)
    }

    fn seats(&self, only: &[Kind], cx: &App) -> Vec<(usize, usize)> {
        let mut taken = [0; Kind::ALL.len()];

        let mut rows: Vec<_> = self
            .search
            .read(cx)
            .hits()
            .iter()
            .enumerate()
            .filter_map(|(at, hit)| {
                let kind = hit.kind();
                let place = taken[seat(kind)];
                taken[seat(kind)] += 1;
                // the top result card already shows the first hit
                let lead = at == 0 && self.filter.is_none();
                (only.contains(&kind) && !lead).then_some((at, place))
            })
            .collect();
        if self.filter.is_none() {
            let hits = self.search.read(cx).hits();
            rows.sort_by_key(|&(at, place)| hits[at].kind() != Kind::Artist || place >= 3);
        }
        rows
    }

    fn deck(
        &self,
        only: &[Kind],
        gutter: Pixels,
        lead: Option<AnyElement>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (id, bar) = ("search-all", &self.mixed);
        let seats = self.seats(only, cx);
        if seats.is_empty() {
            let empty = vacant(t!("search-no-matches"), cx).flex_none();
            return match lead {
                Some(lead) => div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(gutter)
                    .child(lead)
                    .child(empty)
                    .into_any_element(),
                None => empty.into_any_element(),
            };
        }

        let compact = only.len() > 1;
        let theme = *cx.theme();
        let row = snapped(theme.metrics.list_row, window);
        let scroll = bar.read(cx).scroll().clone();
        let me = cx.entity().downgrade();
        let measured = self.lead.clone();
        let tracked = scroll.clone();
        let deck = Deck::new(format!("{id}-deck"))
            .rows((0..seats.len()).map(|_| row))
            .gap(theme.font_size * ROW_GAP)
            .when(lead.is_some(), |deck| {
                deck.on_measure(move |top, _, _| {
                    let content = tracked.bounds().origin.y - scrolled(&tracked);
                    measured.set(top - content);
                })
            })
            .draw(move |index, _, cx| {
                let Some(view) = me.upgrade() else {
                    return div().into_any_element();
                };
                let Some(&(at, place)) = seats.get(index) else {
                    return div().into_any_element();
                };
                let this = view.read(cx);
                let Some(hit) = this.search.read(cx).hits().get(at) else {
                    return div().into_any_element();
                };

                this.row(
                    hit,
                    place,
                    compact,
                    this.cursor == Some(index),
                    &view.downgrade(),
                    cx,
                )
            });

        div()
            .flex_1()
            .min_h_0()
            .child(
                Scroller::new(id, bar)
                    .px(gutter)
                    .pb(theme.metrics.inset)
                    .child(div().flex().flex_col().gap_1().children(lead).child(deck)),
            )
            .into_any_element()
    }
}

fn seat(kind: Kind) -> usize {
    match kind {
        Kind::Song => 0,
        Kind::Artist => 1,
        Kind::Album => 2,
        Kind::Playlist => 3,
    }
}

fn pressed(
    target: Press,
    me: &WeakEntity<SearchView>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let me = me.clone();

    move |_, _, cx| {
        me.update(cx, |this, cx| match &target {
            Press::Song(track) => this
                .playback
                .update(cx, |playback, cx| playback.play_radio(track, cx)),
            Press::Artist(id) => navigate(Destination::Artist(id.clone().into()), cx),
            Press::Album(id) => navigate(Destination::Album(id.clone().into()), cx),
            Press::Playlist(id) => navigate(Destination::Playlist(id.clone().into()), cx),
        })
        .ok();
    }
}

fn menu(
    target: HitMenu,
    me: &WeakEntity<SearchView>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let me = me.clone();

    move |event: &MouseDownEvent, window, cx| {
        window.prevent_default();
        me.update(cx, |this, cx| {
            this.track_menu.reset(cx);
            this.context_menu = Some((target.clone(), event.position));
            cx.notify();
        })
        .ok();
    }
}

fn album_of(hit: &AlbumHit, cx: &App) -> Album {
    Sonora::global(cx)
        .library
        .read(cx)
        .album(&hit.id)
        .cloned()
        .unwrap_or_else(|| Album {
            id: hit.id.clone(),
            name: hit.name.clone(),
            artists: hit.artists.clone(),
            artist_refs: hit.artist_refs.clone(),
            cover: hit.cover.clone(),
            cover_large: hit.cover.clone(),
            release_type: ReleaseType::Album,
            year: 0,
            track_count: 0,
            release_date: String::new(),
            label: String::new(),
            copyrights: Vec::new(),
            added_at: None,
        })
}

fn playlist_of(hit: &PlaylistHit, cx: &App) -> Playlist {
    Sonora::global(cx)
        .library
        .read(cx)
        .playlist(&hit.id)
        .cloned()
        .unwrap_or_else(|| Playlist {
            id: hit.id.clone(),
            name: hit.name.clone(),
            owner: hit.owner.clone(),
            owner_id: String::new(),
            owned: false,
            collaborative: false,
            blend: false,
            public: false,
            cover: hit.cover.clone(),
            track_count: 0,
            modified_at: None,
        })
}

fn artist_of(hit: &ArtistHit, cx: &App) -> SavedArtist {
    let id = hit.id.clone().unwrap_or_default();
    Sonora::global(cx)
        .library
        .read(cx)
        .artist(&id)
        .cloned()
        .unwrap_or_else(|| SavedArtist {
            id,
            name: hit.name.clone(),
            cover: hit.cover.clone(),
            added_at: None,
        })
}

fn soundcloud_track(track: &Track) -> bool {
    track
        .id
        .as_deref()
        .is_some_and(music::soundcloud::is_track_id)
}

fn cover(hit: &Hit) -> Option<String> {
    match hit {
        Hit::Song(track) => track.cover.clone(),
        Hit::Artist(artist) => artist.cover.clone(),
        Hit::Album(album) => album.cover.clone(),
        Hit::Playlist(list) => list.cover.clone(),
    }
}

fn meta(hit: &Hit, compact: bool) -> SharedString {
    match hit {
        Hit::Song(track) => SharedString::from(track.artists.clone()),
        Hit::Album(album) => SharedString::from(album.artists.clone()),
        Hit::Artist(artist) => match compact {
            true => noun(Kind::Artist),
            false => held(artist.saved),
        },
        Hit::Playlist(list) => match list.owner.is_empty() {
            true => noun(Kind::Playlist),
            false => SharedString::from(list.owner.clone()),
        },
    }
}

fn tag(kind: Kind) -> SharedString {
    let noun = noun(kind);
    t!("search-tag", kind = &noun)
}

fn held(saved: usize) -> SharedString {
    match saved {
        0 => noun(Kind::Artist),
        count => t!("search-saved", count = count),
    }
}

fn noun(kind: Kind) -> SharedString {
    match kind {
        Kind::Song => t!("kind-song"),
        Kind::Artist => t!("kind-artist"),
        Kind::Album => t!("kind-album"),
        Kind::Playlist => t!("kind-playlist"),
    }
}

impl Focusable for SearchView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SearchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        // YouTube Music's page gutter
        let pad = Chrome::gutter(window, cx);
        let width = cells::content_width(window, pad * 2., cx);
        let inset = match width > VAST {
            true => (width - VAST) / 2.,
            false => Pixels::ZERO,
        };
        let asked = !self.search.read(cx).query().trim().is_empty();
        let context_menu = self.context_menu.clone().map(|(target, position)| {
            let menu = match target {
                HitMenu::Song(track) => self.track_menu.for_track(&track, cx),
                HitMenu::Album(hit) => album_menu(
                    album_of(&hit, cx),
                    self.playback.clone(),
                    &self.track_menu,
                    cx,
                ),
                HitMenu::Playlist(hit) => {
                    playlist_menu(playlist_of(&hit, cx), self.playback.clone(), cx)
                }
                HitMenu::Artist(hit) => {
                    artist_menu(artist_of(&hit, cx), self.playback.clone(), false, cx)
                }
            };

            Popup::new(position, menu).on_close(cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }))
        });

        // The browse page lays its grid out over the full width, so only results are centred.
        let gutter = match asked {
            true => pad + inset,
            false => pad,
        };
        let results = match self.failure(asked, gutter, cx) {
            Some(failure) => failure,
            None => match asked {
                false => self.browse(gutter, window, cx),
                true => self.everything(gutter, window, cx),
            },
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap_4()
            .pt(theme.metrics.inset)
            .key_context(SEARCH_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::activate_hit))
            .on_action(cx.listener(Self::deselect_hit))
            .when(asked, |this| {
                this.child(div().px(gutter).child(self.chips(cx)))
            })
            .child(results)
            .when_some(context_menu, |this, menu| this.child(menu))
    }
}
