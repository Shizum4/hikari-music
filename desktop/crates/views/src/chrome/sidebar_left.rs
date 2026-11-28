use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, ElementId, Entity, Hsla, MouseButton, MouseDownEvent, Pixels, Render,
    ScrollHandle,
};
use gpui::{Window, div, px};
use music::Playlist;
use router::{
    Destination, LibraryTab, NavEntry, Navigation, NavigationEvent, SettingsTab, navigate,
};
use state::{AppSettings, Library, ProviderInfo, Session, Shelf, Sonora};
use ui::{ActiveTheme as _, Button, Panel, SNUG, Scroller, Shield, Side};

const NAV: [(NavEntry, &str, Destination); 4] = [
    (NavEntry::Home, "icons/house.svg", Destination::Home),
    (NavEntry::Explore, "icons/compass.svg", Destination::Search),
    (
        NavEntry::Library,
        "icons/library-big.svg",
        Destination::Library(LibraryTab::Albums),
    ),
    (
        NavEntry::Downloads,
        "icons/download.svg",
        Destination::Downloading,
    ),
];

const MIN_WIDTH: Pixels = px(160.);
const MAX_WIDTH: Pixels = px(400.);

pub(crate) struct SidebarLeft {
    settings: Entity<AppSettings>,
    session: Entity<Session>,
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
            session,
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
        // A shelf with rows on it belongs in the sidebar even before the session has restored,
        // since a snapshot fills it while the provider is still answering.
        let stocked = self.session.read(cx).authenticated()
            || self.library.read(cx).stocked(Shelf::Streaming);
        let mut rows = Vec::new();
        for (index, (entry, _, destination)) in NAV.iter().enumerate() {
            if !self.settings.read(cx).nav_shown(entry.id()) {
                continue;
            }
            if matches!(destination, Destination::Library(_)) && !stocked {
                continue;
            }
            rows.push(self.nav(index, cx));
        }
        rows
    }

    /// The linked services: the active provider's playlists under its name, and every
    /// other linked account as a row that switches to it. Nothing shows while no
    /// account is linked, since there is no service to list.
    fn services(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let connected: Vec<ProviderInfo> = self
            .session
            .read(cx)
            .connected()
            .filter(|info| !info.guest)
            .collect();
        if connected.is_empty() {
            return Vec::new();
        }
        let mut rows = Vec::new();
        if let Some(active) = connected.iter().find(|info| info.active) {
            rows.push(service_header(active.name, cx));
            rows.push(self.likes_row(active.slug, true, cx));
            let playlists: Vec<Playlist> = self
                .library
                .read(cx)
                .state(Shelf::Streaming)
                .playlists()
                .to_vec();
            rows.extend(
                playlists
                    .iter()
                    .map(|playlist| self.playlist_row(playlist, cx)),
            );
        }
        let session = self.session.clone();
        for info in connected.iter().filter(|info| !info.active) {
            let id = format!("service-switch-{}", info.slug);
            let slug = info.slug.to_owned();
            let switch = {
                let session = session.clone();
                move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                    session.update(cx, |session, cx| session.switch(&slug, cx));
                }
            };
            rows.push(service_row(id, info.name, cx, switch));
            rows.push(self.likes_row(info.slug, false, cx));
        }
        rows
    }

    /// The service's liked songs, always first: its own likes playlist where it keeps
    /// one, the library's favorites everywhere else. A linked service switches first.
    fn likes_row(&self, slug: &'static str, active: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = *cx.theme();
        let accent = theme.sidebar_accent;
        let destination = match self.session.read(cx).likes_playlist(slug) {
            Some(id) => Destination::Playlist(id.into()),
            None => Destination::Library(LibraryTab::Songs),
        };
        let current = active && destination == self.trail.read(cx).current();
        let tint = match current {
            true => theme.foreground,
            false => theme.muted_foreground,
        };
        let session = self.session.clone();

        Button::new(match active {
            true => "service-likes".to_owned(),
            false => format!("service-likes-{slug}"),
        })
        .ghost()
        .label(i18n::lookup("service-likes", None))
        .icon("icons/heart.svg")
        .tint(tint)
        .gap_2p5()
        .justify_start()
        .hover(move |style| style.bg(accent))
        .active(move |style| style.bg(accent))
        .when(current, |button| button.bg(accent))
        .on_click(move |_, _, cx| {
            if !active {
                session.update(cx, |session, cx| session.switch(slug, cx));
            }
            navigate(destination.clone(), cx);
        })
        .into_any_element()
    }

    /// One of the active provider's playlists.
    fn playlist_row(&self, playlist: &Playlist, cx: &mut Context<Self>) -> AnyElement {
        let theme = *cx.theme();
        let accent = theme.sidebar_accent;
        let destination = Destination::Playlist(playlist.id.clone().into());
        let active = destination == self.trail.read(cx).current();
        let tint = match active {
            true => theme.foreground,
            false => theme.muted_foreground,
        };

        Button::new(format!("service-playlist-{}", playlist.id))
            .ghost()
            .label(playlist.name.clone())
            .icon("icons/list-music.svg")
            .tint(tint)
            .gap_2p5()
            .justify_start()
            .hover(move |style| style.bg(accent))
            .active(move |style| style.bg(accent))
            .when(active, |button| button.bg(accent))
            .on_click(move |_, _, cx| navigate(destination.clone(), cx))
            .into_any_element()
    }

    /// The settings entry, always last so it stays at the end of the scroll.
    fn settings_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = *cx.theme();
        let accent = theme.sidebar_accent;
        let destination = Destination::Settings(SettingsTab::General);
        let active = destination.same_section(&self.trail.read(cx).current());
        let tint = match active {
            true => theme.foreground,
            false => theme.muted_foreground,
        };

        nav_row("settings", "nav-settings", tint, accent)
            .icon("icons/settings.svg")
            .when(active, |button| button.bg(accent))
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
        let tint = match active {
            true => theme.foreground,
            false => theme.muted_foreground,
        };

        nav_row(index, entry.key(), tint, accent)
            .icon(icon)
            .when(active, |button| button.bg(accent))
            .on_click(move |_, _, cx| navigate(destination.clone(), cx))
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
        let services = self.services(cx);
        if !services.is_empty() {
            rows.push(separator(cx));
            rows.extend(services);
            rows.push(separator(cx));
        }
        rows.push(self.settings_row(cx));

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
                                    .gap_1()
                                    .w_full()
                                    .p_3()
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

/// A row that switches to a linked service. The label is the provider's own name, so it
/// is passed through rather than looked up.
fn service_row(
    id: String,
    name: &'static str,
    cx: &mut Context<SidebarLeft>,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let theme = *cx.theme();
    let accent = theme.sidebar_accent;

    Button::new(id)
        .ghost()
        .label(name.to_owned())
        .icon("icons/arrow-up-down.svg")
        .tint(theme.muted_foreground)
        .gap_2p5()
        .justify_start()
        .hover(move |style| style.bg(accent))
        .active(move |style| style.bg(accent))
        .trailing(chevron(false))
        .on_click(on_click)
        .into_any_element()
}

/// The name of a service section.
fn service_header(name: &str, cx: &App) -> AnyElement {
    let theme = *cx.theme();

    div()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .min_w_0()
        .h(theme.metrics.control_small)
        .pl_2()
        .pr_1()
        .mt(theme.metrics.pad)
        .mb(px(2.))
        .child(ui::eyebrow(name.to_owned(), cx).min_w_0().truncate())
        .into_any_element()
}

/// A hairline between the navigation, the services and the settings.
fn separator(cx: &App) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .h(px(1.))
        .bg(cx.theme().sidebar_border)
        .my_1()
        .into_any_element()
}

fn chevron(open: bool) -> &'static str {
    match open {
        true => "icons/chevron-down.svg",
        false => "icons/chevron-right.svg",
    }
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
