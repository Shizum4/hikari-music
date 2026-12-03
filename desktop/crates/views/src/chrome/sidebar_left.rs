use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, ElementId, Entity, Hsla, MouseButton, MouseDownEvent, Pixels, Render,
    ScrollHandle,
};
use gpui::{Window, div, px};
use music::Playlist;

use crate::shared::playlist_editor::{Edit, PlaylistEditor};
use router::{Destination, LibraryTab, NavEntry, Navigation, NavigationEvent, navigate};
use state::{Addition, AppSettings, Library, Shelf, Sonora};
use ui::{ActiveTheme as _, Button, Panel, SNUG, Scroller, Shield, Side};

/// Main navigation, including the live download queue.
const NAV: [(NavEntry, &str, Destination); 4] = [
    (NavEntry::Home, "icons/house.svg", Destination::Home),
    (NavEntry::Explore, "icons/compass.svg", Destination::Search),
    (
        NavEntry::Library,
        "icons/library-big.svg",
        Destination::Library(LibraryTab::Playlists),
    ),
    (NavEntry::Downloads, "icons/download.svg", Destination::Downloading),
];
/// Wide enough for the menu button and the logo in the top bar above it.
const MIN_WIDTH: Pixels = px(204.);
const MAX_WIDTH: Pixels = px(440.);

pub(crate) struct SidebarLeft {
    settings: Entity<AppSettings>,
    trail: Entity<Navigation>,
    at: Destination,
    width: Pixels,
    open: bool,
    cramped: bool,
    forced: Option<bool>,
    library: Entity<Library>,
    scrollbar: Entity<ui::Scrollbar>,
}

impl SidebarLeft {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let settings = Sonora::global(cx).settings.clone();
        let session = Sonora::global(cx).session.clone();
        let library = Sonora::global(cx).library.clone();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let me = cx.entity_id();
        let scrollbar = cx.new(|_| ui::Scrollbar::new(ScrollHandle::new()).watching(me));
        let width = px(settings.read(cx).sidebar_width()).clamp(MIN_WIDTH, MAX_WIDTH);
        let open = settings.read(cx).sidebar_open();
        let trail = router::trail(cx);

        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        cx.observe(&trail, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&trail, |this, _, _: &NavigationEvent, cx| {
            this.dismiss(cx);
            cx.notify();
        })
        .detach();

        let at = trail.read(cx).current();

        Self {
            settings,
            trail,
            at,
            width,
            open,
            forced: None,
            cramped: false,
            library,
            scrollbar,
        }
    }

    fn follow(&mut self, current: &Destination) {
        if self.at == *current {
            return;
        }
        self.at = current.clone();
    }

    pub fn is_open(&self) -> bool {
        self.forced.unwrap_or(self.open && !self.cramped)
    }

    pub fn overlays(&self) -> bool {
        self.cramped && self.is_open()
    }

    pub fn overlay_width(&self) -> Pixels {
        match self.overlays() {
            true => self.width,
            false => Pixels::ZERO,
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.overlays() {
            return;
        }
        self.forced = Some(false);
        cx.notify();
    }

    pub fn occupied_width(&self) -> Pixels {
        match self.is_open() && !self.overlays() {
            true => self.width,
            false => Pixels::ZERO,
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        match self.cramped {
            true => self.forced = Some(!self.is_open()),
            false => {
                self.open = !self.open;
                self.persist(cx);
            }
        }
        cx.notify();
    }

    fn ceiling(&self, window: &Window, cx: &Context<Self>) -> Pixels {
        let reserved = match self.overlays() {
            true => Pixels::ZERO,
            false => SNUG + super::Chrome::reserved_right(cx),
        };

        super::cap(MIN_WIDTH, MAX_WIDTH, reserved, window)
    }

    /// Flips into or out of the cramped state from the room the window leaves
    /// once `right` pixels are held back for the right sidebar. This runs inside
    /// a render, where a notify schedules nothing, so a flip asks for a full
    /// window refresh instead. That effect lands once the draw is over.
    pub fn adapt(&mut self, right: Pixels, window: &Window, cx: &mut App) {
        self.width = ui::snapped(self.width, window);

        let space_left = window.viewport_size().width - self.width - right;
        let cramped = space_left < SNUG;
        if cramped != self.cramped {
            self.cramped = cramped;
            self.forced = None;
            cx.refresh_windows();
        }
    }

    /// The navigation entries.
    fn navigation(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (index, (entry, _, _)) in NAV.iter().enumerate() {
            if self.settings.read(cx).nav_shown(entry.id()) {
                rows.push(self.nav(index, cx));
            }
        }
        rows
    }

    /// The "New playlist" pill and every playlist of the profile, local shelf first.
    fn playlists(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = *cx.theme();
        let library = self.library.read(cx);
        let playlists: Vec<Playlist> = [Shelf::Local, Shelf::Streaming]
            .into_iter()
            .flat_map(|shelf| library.state(shelf).playlists().to_vec())
            .collect();
        let mut rows = vec![
            Button::new("sidebar-new-playlist")
                .label(i18n::lookup("nav-new-playlist", None))
                .icon("icons/plus.svg")
                .fill(theme.muted, theme.secondary_hover)
                .rounded_full()
                .h(theme.metrics.field)
                .mx(theme.zoomed(8.))
                .mb(theme.zoomed(16.))
                .text_size(theme.text(ui::Text::Body))
                .font_weight(gpui::FontWeight::MEDIUM)
                .on_click(|_, window, cx| {
                    PlaylistEditor::open(
                        Edit::Create {
                            addition: Addition::Tracks(Vec::new()),
                            shelf: Shelf::Local,
                        },
                        window,
                        cx,
                    )
                })
                .into_any_element(),
        ];
        rows.extend(
            playlists
                .iter()
                .map(|playlist| self.playlist_row(playlist, cx)),
        );
        rows
    }

    /// One of the profile's playlists, two lines like YouTube Music's guide: the name, then the
    /// owner, or the song count where there is none.
    fn playlist_row(&self, playlist: &Playlist, cx: &mut Context<Self>) -> AnyElement {
        let theme = *cx.theme();
        let accent = theme.sidebar_accent;
        let destination = Destination::Playlist(playlist.id.clone().into());
        let active = destination == self.trail.read(cx).current();
        let byline: gpui::SharedString = match playlist.owner.trim() {
            "" => i18n::t!("count-songs", count = playlist.track_count),
            owner => owner.to_owned().into(),
        };

        let group: gpui::SharedString = format!("sidebar-playlist-{}", playlist.id).into();
        let origin = state::Origin {
            whence: state::Whence::Playlist,
            id: playlist.id.clone(),
            name: Some(playlist.name.clone().into()),
        };
        let play = div()
            .flex_none()
            .invisible()
            .group_hover(group.clone(), |style| style.visible())
            .child(
                Button::new(ElementId::Name(format!("sidebar-play-{}", playlist.id).into()))
                    .ghost()
                    .small()
                    .icon("icons/play-filled.svg")
                    .tooltip("play-resume")
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let playback = Sonora::global(cx).playback.clone();
                        let origin = origin.clone();
                        playback.update(cx, |playback, cx| playback.play_origin(origin, cx));
                    }),
            );

        div()
            .id(ElementId::Name(format!("service-playlist-{}", playlist.id).into()))
            .group(group)
            .flex()
            .items_center()
            .gap_1()
            .flex_none()
            .w_full()
            .h(theme.zoomed(48.))
            .px(theme.zoomed(16.))
            .rounded(theme.zoomed(8.))
            .cursor_pointer()
            .hover(move |style| style.bg(accent))
            .active(move |style| style.bg(accent))
            .when(active, |row| row.bg(accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(
                        div()
                            .truncate()
                            .text_size(theme.text(ui::Text::Body))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.foreground)
                            .child(playlist.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(theme.text(ui::Text::Small))
                            .text_color(theme.muted_foreground)
                            .child(byline),
                    ),
            )
            .child(play)
            .on_click(move |_, _, cx| navigate(destination.clone(), cx))
            .into_any_element()
    }

    /// One navigation entry, lit while its section is current.
    fn nav(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = *cx.theme();
        let accent = theme.sidebar_accent;
        let (entry, icon, destination) = NAV[index].clone();
        let current = self.trail.read(cx).current();
        let active = destination.same_section(&current);
        let tint = theme.foreground;

        nav_row(index, entry.key(), tint, accent)
            .icon(icon)
            .icon_large()
            .text_size(theme.text(ui::Text::Body))
            .font_weight(gpui::FontWeight::MEDIUM)
            .rounded(theme.zoomed(8.))
            .h(theme.zoomed(48.))
            .px_4()
            .gap_3()
            .when(active, |button| button.bg(accent))
            .on_click(move |_, _, cx| {
                // Explore is the search page with nothing asked, so it drops a leftover query.
                if destination == Destination::Search
                    && let Some(field) = crate::screens::search::SearchField::get(cx)
                {
                    field.update(cx, |input, cx| input.set_text("", cx));
                }
                navigate(destination.clone(), cx)
            })
            .into_any_element()
    }

    fn persist(&self, cx: &mut Context<Self>) {
        let width = self.width / px(1.);
        let open = self.open;
        self.settings
            .update(cx, |settings, cx| settings.set_sidebar(width, open, cx));
    }
}

impl Render for SidebarLeft {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let sidebar_bg = theme.sidebar;
        let sidebar_border = theme.sidebar_border;

        let current = self.trail.read(cx).current();
        self.follow(&current);
        self.adapt(super::Chrome::reserved_right(cx), window, cx);

        let mut rows = self.navigation(cx);
        rows.push(separator(cx));
        rows.extend(self.playlists(cx));

        let overlaid = self.overlays();
        let panel = Panel::new("sidebar-left", Side::Left, self.width)
            .limits(MIN_WIDTH, MAX_WIDTH)
            .reach(self.ceiling(window, cx))
            .clears_scrollbar()
            .on_resize(cx.listener(|this, width: &Pixels, _, cx| {
                this.width = *width;
                this.persist(cx);
                cx.notify();
            }))
            .when(!self.is_open(), |this| this.hidden())
            .when(!theme.transparent, |this| this.bg(sidebar_bg))
            .border_color(sidebar_border)
            .when(overlaid, |this| {
                this.occlude().absolute().left_0().top_0().bottom_0()
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        Scroller::new("sidebar-left-rows", &self.scrollbar)
                            .size_full()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .w_full()
                                    .p_2()
                                    // Leave the last row somewhere to go, clear of the
                                    // button that floats over the bottom.
                                    .pb(ui::perch_room(cx))
                                    .children(rows),
                            ),
                    )
                    .children(ui::return_top("sidebar-return-top", &self.scrollbar, cx)),
            );

        match overlaid {
            false => panel.into_any_element(),
            true => div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .child(
                    Shield::new("sidebar-shield")
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _, cx| this.dismiss(cx)),
                        ),
                )
                .child(panel)
                .into_any_element(),
        }
    }
}

/// A hairline between the navigation, the services and the settings.
fn separator(cx: &App) -> AnyElement {
    div()
        .flex_none()
        .mx(cx.theme().zoomed(16.))
        .h(px(1.))
        .bg(cx.theme().sidebar_border)
        .my(cx.theme().zoomed(16.))
        .into_any_element()
}

fn nav_row(id: impl Into<ElementId>, key: &'static str, tint: Hsla, accent: Hsla) -> Button {
    Button::new(id)
        .ghost()
        .label(i18n::lookup(key, None))
        .tint(tint)
        .gap_2p5()
        .justify_start()
        .hover(move |style| style.bg(accent))
        .active(move |style| style.bg(accent))
}
