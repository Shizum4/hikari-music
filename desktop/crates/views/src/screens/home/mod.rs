use std::rc::Rc;

use crate::chrome::Chrome;
use crate::shared::menus::{Item, ItemMenu};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, MouseDownEvent, Pixels, Point, Render, ScrollHandle, WeakEntity,
    Window, div, px,
};
use i18n::t;
use music::{GenreItem, GenreSection};
use state::{Home, Network, Playback, PlaybackState, SessionState, Shelf, Sonora};
use ui::{ActiveTheme as _, Lazy, Mode, Popup, Scrollbar, Scroller};

use crate::shared::cells;
use crate::shared::picks::{Picks, Shape};
use crate::shared::shelves::Shelves;
use crate::shared::tracks::{PlaybackStatus, playback_status};
use crate::shared::trouble;

const STEADY: Pixels = px(0.5);

pub(crate) struct HomeView {
    home: Entity<Home>,
    playback: Entity<Playback>,
    playback_status: PlaybackStatus,
    shelves: Entity<Shelves>,
    width: Pixels,
    quick_picks: Pager,
    scrollbar: Entity<Scrollbar>,
    /// The submenu state of a track's context menu.
    menus: ItemMenu,
    context_menu: Option<(Item, Point<Pixels>)>,
}

#[derive(Default)]
struct Pager {
    columns: usize,
    page: usize,
}

impl Pager {
    fn fit(&mut self, columns: usize, pages: usize) -> usize {
        if self.columns != columns {
            self.columns = columns;
            self.page = 0;
        }
        self.page = self.page.min(pages.saturating_sub(1));
        self.page
    }
}

impl HomeView {
    pub(crate) fn new(
        home: Entity<Home>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let me = cx.entity_id();
        let playlist_scrollbar = cx.new(|_| Scrollbar::inset().watching(me));
        let menus = ItemMenu::new(playlist_scrollbar, cx);

        cx.observe(&home, |this, _, cx| {
            this.menus.reset(cx);
            this.context_menu = None;
            cx.notify();
        })
        .detach();
        let chrome = Chrome::entity(cx);
        cx.observe(&chrome, |_, _, cx| cx.notify()).detach();

        let library = Sonora::global(cx).library.clone();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let updates = Sonora::global(cx).updates.clone();
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();

        let shelves = cx.new(|_| Shelves::new("home-shelf", me, playback.clone()).roomy());
        cx.observe(&shelves, |_, _, cx| cx.notify()).detach();

        let current_playback = playback_status(&playback, cx);
        cx.observe(&playback, |this, playback, cx| {
            let current = playback_status(&playback, cx);
            if this.playback_status != current {
                this.playback_status = current;
                cx.notify();
            }
        })
        .detach();

        Self {
            home,
            playback,
            playback_status: current_playback,
            shelves,
            width: Pixels::ZERO,
            quick_picks: Pager::default(),
            scrollbar: cx.new(|_| Scrollbar::new(ScrollHandle::new()).watching(me)),
            menus,
            context_menu: None,
        }
    }

    /// Tells the feed whether this page is the one on screen, so it lands changes to what is
    /// drawn only while nobody is looking.
    pub(crate) fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.home
            .update(cx, |home, cx| home.set_visible(visible, cx));
    }

    /// The Quick picks deck, headed by the name of the account it was drawn from. It is the
    /// one deck on the page: what the provider lists as played lately and its picks after
    /// them, a skeleton while they are on their way. Three rows of three, paged with the
    /// arrows in its head, tracks only: playlists and likes have their own places.
    fn quick_picks(&mut self, width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        // YouTube Music's Quick picks: four rows to a column
        const ROWS: usize = 4;
        let items: Rc<Vec<GenreItem>> = Rc::new(
            self.home
                .read(cx)
                .quick_picks()
                .iter()
                .filter(|item| matches!(item, GenreItem::Track(_)))
                .cloned()
                .collect(),
        );
        let shape = Shape::rows(width, items.len(), ROWS);
        let pages = shape.pages;
        let page = self.quick_picks.fit(shape.columns, shape.pages);
        let name = match self.home.read(cx).is_local(cx) {
            true => None,
            false => match Sonora::global(cx).session.read(cx).state() {
                SessionState::SignedIn(profile) => Some(profile.display_name.clone()),
                _ => None,
            },
        };
        let opened = items.clone();
        let home = cx.entity().downgrade();

        Picks::mixed("quick-picks", items, self.playback.clone(), width, page)
            .title("home-quick-picks")
            .rows(ROWS)
            .vacancy("home-quick-picks-empty")
            .loading(self.home.read(cx).is_loading(cx))
            .when_some(name.filter(|name| !name.is_empty()), |deck, name| {
                deck.eyebrow(name)
            })
            .on_previous(cx.listener(|this, _, _, cx| {
                this.quick_picks.page = this.quick_picks.page.saturating_sub(1);
                this.context_menu = None;
                cx.notify();
            }))
            .on_next(cx.listener(move |this, _, _, cx| {
                this.quick_picks.page = (this.quick_picks.page + 1).min(pages.saturating_sub(1));
                this.context_menu = None;
                cx.notify();
            }))
            .on_context_menu(move |place, event, _, cx| {
                open_item_menu(&home, &opened, place, event, cx);
            })
            .into_any_element()
    }

    /// The page home shows in place of its shelves: the No connection state the moment the
    /// network is gone, and the reason its feed failed otherwise. Neither shows while the
    /// profile's own sections have something to draw. Asking for the feed again is the retry,
    /// and it starts the pauses between tries over.
    fn failure(&self, cx: &Context<Self>) -> Option<AnyElement> {
        // the profile's own sections need no network, so they still show
        if !self.home.read(cx).taste_sections().is_empty() {
            return None;
        }
        let reason = match Network::lost(cx) {
            true => None,
            false => Some(self.home.read(cx).error()?.to_owned()),
        };
        let home = self.home.clone();

        Some(
            trouble::lost(
                "home-lost",
                t!("trouble-not-loaded"),
                reason.as_deref(),
                move |_, _, cx| {
                    home.update(cx, |home, cx| home.retry(cx));
                },
            )
            .size_full()
            .into_any_element(),
        )
    }
}

impl Render for HomeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(failure) = self.failure(cx) {
            return div().size_full().child(failure).into_any_element();
        }

        let theme = *cx.theme();
        let gutter = Chrome::gutter(window, cx);
        let available = cells::content_width(window, gutter * 2., cx);
        if (available - self.width).abs() >= STEADY {
            self.width = available;
        }
        let context_menu = self.context_menu.clone().map(|(item, position)| {
            let menu = item.menu(&self.menus, self.playback.clone(), false, cx);
            Popup::new(position, menu).on_close(cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }))
        });

        let view = cx.entity();
        let picks = Lazy::new("home-quick-picks", move |_, cx| {
            view.update(cx, |this, cx| this.quick_picks(available, cx))
        });
        let feed = self.home.read(cx).sections();
        let feeding = self.home.read(cx).is_feeding();
        let playlists = Sonora::global(cx).library.read(cx).state(Shelf::Streaming).playlists();
        let from_library = (!playlists.is_empty()).then(|| GenreSection {
            title: t!("home-from-library").to_string(),
            items: playlists.iter().cloned().map(GenreItem::Playlist).collect(),
        });
        // The profile's playlists and listening history lead the provider's shelves.
        let sections: Rc<Vec<GenreSection>> = Rc::new(
            from_library.into_iter()
                .chain(self.home.read(cx).taste_sections().iter().map(|(key, items)| GenreSection {
                    title: i18n::lookup(key, None).to_string(),
                    items: items.clone(),
                }))
                .chain(feed.iter().cloned())
                .collect(),
        );
        let width = self.width;
        let shelves = self
            .shelves
            .update(cx, |shelves, cx| match feed.is_empty() && feeding {
                true if !sections.is_empty() => {
                    let mut shown = vec![shelves.render(sections, Mode::Grid, width, window, cx)];
                    shown.extend(shelves.pending(width, cx));
                    shown
                }
                true => shelves.pending(width, cx),
                false => vec![shelves.render(sections, Mode::Grid, width, window, cx)],
            });

        let resume = self.playback.read(cx);
        let continue_listening = (resume.state() == &PlaybackState::Paused)
            .then(|| resume.track()).flatten()
            .map(|track| {
                let playback = self.playback.clone();
                ui::Button::new("home-resume-playback")
                    .label(t!("home-resume-playback", track = &track.name))
                    .on_click(move |_, _, cx| playback.update(cx, |playback, cx| playback.resume(cx)))
            });

        Scroller::new("home-page", &self.scrollbar)
            .px(gutter)
            .pt(theme.zoomed(24.))
            .pb(theme.zoomed(48.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.zoomed(36.))
                    .children(update_card(cx))
                    .children(continue_listening)
                    .child(picks)
                    .children(shelves),
            )
            .when_some(context_menu, |this, menu| this.child(menu))
            .into_any_element()
    }
}

/// An update answered with Later on the prompt, or else the running release's What's new
/// until it is closed, both above Quick picks like on Android.
fn update_card(cx: &mut Context<HomeView>) -> Option<AnyElement> {
    use ui::{Button, Text};
    let updates = Sonora::global(cx).updates.clone();
    let theme = *cx.theme();
    let read = updates.read(cx);
    let (title, lines, action) = match read.state() {
        state::UpdateState::Offered(release) if read.prompt(cx).is_none() => (
            t!("update-available", version = release.version.as_str()),
            release.highlights.clone(),
            Button::new("home-update-now")
                .label(t!("update-now"))
                .primary()
                .small()
                .on_click({
                    let updates = updates.clone();
                    move |_, _, cx| updates.update(cx, |updates, cx| updates.install(cx))
                }),
        ),
        _ if !read.whats_new(cx).is_empty() => (
            t!("home-whats-new", version = state::Updates::version()),
            read.whats_new(cx).to_vec(),
            Button::new("home-whats-new-close")
                .ghost()
                .small()
                .icon("icons/x.svg")
                .tooltip("common-dismiss")
                .on_click({
                    let updates = updates.clone();
                    move |_, _, cx| updates.update(cx, |updates, cx| updates.close_whats_new(cx))
                }),
        ),
        _ => return None,
    };
    let lines = lines.into_iter().map(|line| {
        div()
            .flex()
            .flex_col()
            .min_w(px(180.))
            .flex_1()
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(line.title))
            .child(
                div()
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground)
                    .child(line.text),
            )
    });
    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p(theme.metrics.pad)
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                    .child(action),
            )
            .child(div().flex().flex_wrap().gap_4().children(lines))
            .into_any_element(),
    )
}

fn open_item_menu(
    home: &WeakEntity<HomeView>,
    items: &Rc<Vec<GenreItem>>,
    place: usize,
    event: &MouseDownEvent,
    cx: &mut gpui::App,
) {
    let Some(item) = items.get(place).and_then(Item::of) else {
        return;
    };
    let Some(home) = home.upgrade() else {
        return;
    };
    home.update(cx, |this, cx| {
        this.menus.reset(cx);
        this.context_menu = Some((item, event.position));
        cx.notify();
    });
}
