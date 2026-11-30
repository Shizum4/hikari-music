use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, EntityId, FontWeight, Hsla, Pixels, Point,
    ScrollHandle, ScrollWheelEvent, SharedString, WeakEntity, Window, div, point, px, relative,
};
use std::rc::Rc;

use i18n::t;
use music::{GenreItem, GenreSection};
use router::{Destination, navigate};
use state::Playback;
use ui::{ActiveTheme as _, Button, Card, Deck, Glide, Mode, Skeleton, Text, heading, snapped};

use crate::chrome::Chrome;

use crate::shared::album_grid::{CardGrid, CardLayout};
use crate::shared::cards;

const PLATE: Pixels = px(260.);
const LANES: usize = 5;
const ROWS: usize = 3;
const STEADY: Pixels = px(0.5);
const PENDING: usize = 3;
const RAIL_GAP: Pixels = px(24.);
/// YouTube Music's round shelf arrows and its More pill.
pub(crate) const NAV_BUTTON: Pixels = px(36.);
const STACK_GAP: Pixels = px(32.);
const LANE_GAP: Pixels = px(8.);
/// The tighter pitch of the explore genre rows.
const GENRE_GAP: Pixels = px(4.);
const HEADING_GAP: Pixels = px(12.);

const TITLE_LEADING: f32 = 1.2;
const HEADING: Pixels = px(140.);

pub(crate) struct Shelves {
    id: &'static str,
    host: EntityId,
    playback: Entity<Playback>,
    rails: Vec<(ScrollHandle, Glide)>,
    roomy: bool,
    pages: Vec<usize>,
    expanded: Vec<bool>,
}

impl Shelves {
    pub(crate) fn new(id: &'static str, host: EntityId, playback: Entity<Playback>) -> Self {
        Self {
            id,
            host,
            playback,
            rails: Vec::new(),
            roomy: false,
            pages: Vec::new(),
            expanded: Vec::new(),
        }
    }

    /// Keeps the larger cards, for the home page.
    pub(crate) fn roomy(mut self) -> Self {
        self.roomy = true;
        self
    }

    fn layout(&self, width: Pixels) -> CardLayout {
        match self.roomy {
            true => CardLayout::roomy(width),
            false => CardGrid::layout(width),
        }
    }

    fn tag(&self, kind: &str, place: usize) -> SharedString {
        SharedString::from(format!("{}-{kind}-{place}", self.id))
    }

    pub(crate) fn pending(&self, width: Pixels, cx: &App) -> Vec<AnyElement> {
        let theme = *cx.theme();
        let layout = self.layout(width);

        (0..PENDING)
            .map(|shelf| {
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        Skeleton::new()
                            .w(HEADING)
                            .h(theme.text(Text::Large))
                            .rounded(theme.radius),
                    )
                    .child(div().flex().w_full().gap_4().overflow_hidden().children(
                        (0..layout.columns).map(|place| {
                            Card::skeleton(self.tag("pending", shelf * 100 + place))
                                .tile(layout.card)
                        }),
                    ))
                    .into_any_element()
            })
            .collect()
    }

    pub(crate) fn reset(&mut self) {
        self.rails.clear();
    }

    pub(crate) fn render(
        &mut self,
        sections: Rc<Vec<GenreSection>>,
        mode: Mode,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        while self.rails.len() < sections.len() {
            let mut glide = Glide::default();
            glide.watch(self.host);
            self.rails.push((ScrollHandle::new(), glide));
            self.pages.push(0);
            self.expanded.push(false);
        }
        for (scroll, glide) in &self.rails {
            glide.sync(scroll);
        }

        let heights: Vec<Pixels> = sections
            .iter()
            .enumerate()
            .map(|(place, section)| self.height(place, section, mode, width, window, cx))
            .collect();
        let me = cx.entity().downgrade();

        let stack = Deck::new(self.tag("stack", 0))
            .rows(heights)
            .gap(STACK_GAP)
            .draw(move |place, window, cx| {
                let Some(view) = me.upgrade() else {
                    return div().into_any_element();
                };
                let Some(section) = sections.get(place) else {
                    return div().into_any_element();
                };
                let holder = view.downgrade();
                let shelves = view.read(cx);

                match mode {
                    Mode::Grid => shelves.rail(place, &sections, width, &holder, window, cx),
                    Mode::List => shelves.lane(place, section, width, window, cx),
                }
            });

        div().relative().w_full().child(stack).into_any_element()
    }

    fn height(
        &self,
        place: usize,
        section: &GenreSection,
        mode: Mode,
        width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let theme = *cx.theme();
        let head = head(window, cx) + HEADING_GAP;
        let body = match mode {
            Mode::Grid => {
                let layout = self.layout(width);
                let tall = Card::tile_height(layout.card, window, cx);
                match self.roomy && self.expanded.get(place).is_some_and(|open| *open) {
                    // Every card unwrapped: as many rows as full columns take, the
                    // last one short when the shelf does not fill it.
                    true => {
                        let rows = section.items.len().div_ceil(layout.columns.max(1)).max(1);
                        tall * rows as f32 + layout.gap * rows.saturating_sub(1) as f32
                    }
                    false => tall,
                }
            }
            Mode::List => {
                let lanes = lanes(width);
                let rows = section.items.len().min(lanes * ROWS).div_ceil(lanes);
                let row = snapped(theme.metrics.list_row, window);
                row * rows as f32 + LANE_GAP * rows.saturating_sub(1) as f32
            }
        };

        head + body
    }

    fn lane(
        &self,
        place: usize,
        section: &GenreSection,
        width: Pixels,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let lanes = lanes(width);
        let cards = section
            .items
            .iter()
            .take(lanes * ROWS)
            .enumerate()
            .map(|(index, item)| self.card(place * 100 + index, item, None, cx))
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_end()
                    .h(head(window, cx))
                    .child(shelf_title(i18n::translate(&section.title), window, cx)),
            )
            .child(spread(cards, lanes))
            .into_any_element()
    }

    fn rail(
        &self,
        place: usize,
        sections: &Rc<Vec<GenreSection>>,
        width: Pixels,
        me: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let Some(section) = sections.get(place) else {
            return div().into_any_element();
        };
        if self.roomy {
            return self.paged_rail(place, sections, width, me, window, cx);
        }
        let layout = self.layout(width);
        let (handle, glide) = self.rails[place].clone();
        let crowded = section.items.len() > layout.columns;
        let feed = sections.clone();
        let drawn = me.clone();
        let card = layout.card;
        let tall = Card::tile_height(card, window, cx);

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap_4()
                    .h(head(window, cx))
                    .child(shelf_title(i18n::translate(&section.title), window, cx))
                    .when(crowded, |this| {
                        this.child(self.arrows(place, &handle, &glide, me))
                    }),
            )
            .child(
                div()
                    .id((self.id, place))
                    .w_full()
                    .h(tall)
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&handle)
                    .on_scroll_wheel({
                        let scroll = handle.clone();
                        let glide = glide.clone();
                        move |event: &ScrollWheelEvent, window, _| {
                            if !sideways(event) {
                                return;
                            }
                            glide.nudge(&scroll, window);
                        }
                    })
                    .child(
                        Deck::new(self.tag("rail", place))
                            .across()
                            .rows(section.items.iter().map(|_| card))
                            .gap(RAIL_GAP)
                            .draw(move |index, _, cx| {
                                let Some(view) = drawn.upgrade() else {
                                    return div().into_any_element();
                                };
                                let Some(item) =
                                    feed.get(place).and_then(|section| section.items.get(index))
                                else {
                                    return div().into_any_element();
                                };

                                view.read(cx)
                                    .card(place * 100 + index, item, Some(card), cx)
                            }),
                    ),
            )
            .into_any_element()
    }

    /// A roomy rail pages by whole cards, quick-picks style, instead of gliding: with
    /// one card size a page is always full cards, never a cut one. See all unwraps the
    /// rail into every card at once.
    fn paged_rail(
        &self,
        place: usize,
        sections: &Rc<Vec<GenreSection>>,
        width: Pixels,
        me: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let Some(section) = sections.get(place) else {
            return div().into_any_element();
        };
        let layout = self.layout(width);
        let size = layout.columns.max(1);
        let pages = section.items.len().div_ceil(size).max(1);
        let page = self.pages.get(place).copied().unwrap_or(0).min(pages - 1);
        let expanded = self.expanded.get(place).is_some_and(|open| *open);
        let card = layout.card;
        let crowded = section.items.len() > size;

        let head = div()
            .flex()
            .items_end()
            .justify_between()
            .gap_4()
            .h(head(window, cx))
            .child(shelf_title(i18n::translate(&section.title), window, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .when(!expanded && crowded, |this| {
                        this.child(self.page_button(place, pages, page, false, me))
                            .child(self.page_button(place, pages, page, true, me))
                    })
                    .when(crowded, |this| {
                        this.child(self.more_button(place, expanded, me))
                    }),
            );

        if expanded {
            return div()
                .flex()
                .flex_col()
                .gap_4()
                .child(head)
                .child(
                    div().flex().flex_wrap().w_full().gap(layout.gap).children(
                        section.items.iter().enumerate().map(|(index, item)| {
                            self.card(place * 100 + index, item, Some(card), cx)
                        }),
                    ),
                )
                .into_any_element();
        }

        let start = page * size;
        let shown = (start..(start + size).min(section.items.len())).len();
        let feed = sections.clone();
        let drawn = me.clone();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(head)
            .child(
                div().w_full().h(Card::tile_height(card, window, cx)).child(
                    Deck::new(self.tag("rail", place))
                        .across()
                        .rows((0..shown).map(|_| card))
                        .gap(layout.gap)
                        .draw(move |index, _, cx| {
                            let Some(view) = drawn.upgrade() else {
                                return div().into_any_element();
                            };
                            let Some(item) = feed
                                .get(place)
                                .and_then(|section| section.items.get(start + index))
                            else {
                                return div().into_any_element();
                            };

                            view.read(cx)
                                .card(place * 100 + start + index, item, Some(card), cx)
                        }),
                ),
            )
            .into_any_element()
    }

    fn page_button(
        &self,
        place: usize,
        pages: usize,
        page: usize,
        forward: bool,
        me: &WeakEntity<Self>,
    ) -> Button {
        let held = me.clone();

        Button::new(self.tag(
            match forward {
                true => "shelf-next",
                false => "shelf-previous",
            },
            place,
        ))
        .small()
        .outline()
        .rounded_full()
        .size(NAV_BUTTON)
        .px_0()
        .icon(match forward {
            true => "icons/chevron-right.svg",
            false => "icons/chevron-left.svg",
        })
        .tooltip(match forward {
            true => "common-next",
            false => "common-previous",
        })
        .disabled(match forward {
            true => page + 1 >= pages,
            false => page == 0,
        })
        .on_click(move |_, _, cx| {
            held.update(cx, |shelves, cx| {
                let held = &mut shelves.pages[place];
                *held = match forward {
                    true => (*held + 1).min(pages.saturating_sub(1)),
                    false => held.saturating_sub(1),
                };
                cx.notify();
            })
            .ok();
        })
    }

    fn more_button(&self, place: usize, expanded: bool, me: &WeakEntity<Self>) -> Button {
        let held = me.clone();

        Button::new(self.tag("shelf-more", place))
            .small()
            .outline()
            .rounded_full()
            .h(NAV_BUTTON)
            .px_4()
            .label(match expanded {
                true => t!("shelf-show-less"),
                false => t!("shelf-see-all"),
            })
            .on_click(move |_, _, cx| {
                held.update(cx, |shelves, cx| {
                    if let Some(open) = shelves.expanded.get_mut(place) {
                        *open = !*open;
                    }
                    cx.notify();
                })
                .ok();
            })
    }

    fn arrows(
        &self,
        place: usize,
        handle: &ScrollHandle,
        glide: &Glide,
        me: &WeakEntity<Self>,
    ) -> AnyElement {
        let at = glide.goal(handle).x;
        let reach = handle.max_offset().x;

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(
                self.arrow(self.tag("previous", place), false, handle, glide, me)
                    .disabled(at >= -STEADY),
            )
            .child(
                self.arrow(self.tag("next", place), true, handle, glide, me)
                    .disabled(reach > Pixels::ZERO && at <= STEADY - reach),
            )
            .into_any_element()
    }

    fn arrow(
        &self,
        id: impl Into<ElementId>,
        forward: bool,
        handle: &ScrollHandle,
        glide: &Glide,
        me: &WeakEntity<Self>,
    ) -> Button {
        let handle = handle.clone();
        let glide = glide.clone();
        let me = me.clone();

        Button::new(id)
            .small()
            .outline()
            .rounded_full()
            .size(NAV_BUTTON)
            .px_0()
            .icon(match forward {
                true => "icons/chevron-right.svg",
                false => "icons/chevron-left.svg",
            })
            .tooltip(match forward {
                true => "common-next",
                false => "common-previous",
            })
            .on_click(move |_, window, cx| {
                slide(&handle, &glide, forward, window);
                me.update(cx, |_, cx| cx.notify()).ok();
            })
    }

    fn card(&self, id: usize, item: &GenreItem, tile: Option<Pixels>, cx: &App) -> AnyElement {
        cards::item_card(slot("item", id), item, &self.playback, cx)
            .map(|card| dressed(card, tile, cx))
            .into_any_element()
    }
}

pub(crate) fn plate(id: impl Into<ElementId>, genre: &music::Genre, cx: &App) -> AnyElement {
    let theme = *cx.theme();
    let opened = SharedString::from(genre.id.clone());

    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .h_full()
        .rounded(theme.radius)
        .bg(theme.secondary)
        .cursor_pointer()
        .child(
            div()
                .w(px(4.))
                .h_full()
                .rounded_l(theme.radius)
                .bg(color(&genre.id)),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .child(genre.name.clone())
                .font_weight(FontWeight::SEMIBOLD),
        )
        .on_click(move |_, _, cx| navigate(Destination::Genre(opened.clone()), cx))
        .into_any_element()
}

/// One fixed palette, only here: genre rows need distinct hues no theme holds, and the
/// row bodies stay themed so text keeps its contrast.
const GENRE_COLORS: [u32; 12] = [
    0xe13300, 0xff8a00, 0xffc400, 0x148a08, 0x00a170, 0x00b3d7, 0x1e3264, 0x477d95, 0x8d67ab,
    0xe8115b, 0xba5d07, 0x7d4bff,
];

fn color(id: &str) -> Hsla {
    let hash = id.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    gpui::rgb(GENRE_COLORS[hash as usize % GENRE_COLORS.len()]).into()
}

pub(crate) fn grid(
    id: &'static str,
    genres: Rc<Vec<music::Genre>>,
    width: Pixels,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let lanes = lanes(width);
    let row = snapped(cx.theme().metrics.list_row, window);
    let rows = genres.len().div_ceil(lanes);

    Deck::new(id)
        .rows((0..rows).map(|_| row))
        .gap(GENRE_GAP)
        .draw(move |place, _, cx| {
            let first = place * lanes;
            let cells = (first..(first + lanes).min(genres.len()))
                .map(|index| plate((id, index), &genres[index], cx));

            div()
                .flex()
                .w_full()
                .gap_2()
                .children(cells.map(|cell| div().flex().flex_col().flex_1().min_w_0().child(cell)))
                .into_any_element()
        })
        .into_any_element()
}

fn lanes(width: Pixels) -> usize {
    ((width / PLATE).floor().max(1.) as usize).min(LANES)
}

fn spread(cards: Vec<AnyElement>, lanes: usize) -> Div {
    let mut columns: Vec<Vec<AnyElement>> = (0..lanes).map(|_| Vec::new()).collect();
    for (place, card) in cards.into_iter().enumerate() {
        columns[place % lanes].push(card);
    }

    div()
        .flex()
        .w_full()
        .gap_2()
        .children(columns.into_iter().map(|column| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .flex_col()
                .gap_2()
                .children(column)
        }))
}

pub(crate) fn head(window: &Window, cx: &App) -> Pixels {
    let theme = *cx.theme();

    snapped(title_size(window, cx) * TITLE_LEADING, window).max(theme.metrics.control_small)
}

/// YouTube Music's shelf title: bold, 45 px once the content column is wide (1600 px window)
/// and 28 px under that. Inter runs wider than YouTube Sans, so the wide size is 40 here to
/// keep about the same line length.
fn title_size(window: &Window, cx: &App) -> Pixels {
    let theme = cx.theme();
    match Chrome::content(window, cx) >= theme.zoomed(1200.) {
        true => theme.zoomed(40.),
        false => theme.zoomed(28.),
    }
}

pub(crate) fn shelf_title(label: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    heading(label, cx)
        .text_size(title_size(window, cx))
        .line_height(relative(TITLE_LEADING))
        .font_weight(gpui::FontWeight::BOLD)
}

fn dressed(card: Card, tile: Option<Pixels>, cx: &App) -> Card {
    match tile {
        Some(width) => card.tile(width).flat(),
        None => card.bg(cx.theme().secondary),
    }
}

fn slide(handle: &ScrollHandle, glide: &Glide, forward: bool, window: &mut Window) {
    let page = handle.bounds().size.width;
    let at = glide.goal(handle);
    let next = match forward {
        true => at.x - page,
        false => at.x + page,
    };

    glide.aim(handle, point(next, at.y), window);
}

/// One horizontal card rail outside a shelf page: a heading with paging arrows over a
/// sideways scroller. Artist and album pages draw their recommendations with these, so
/// neither rebuilds the scroll plumbing a shelf keeps for its sections.
pub(crate) struct Rail {
    scroll: ScrollHandle,
    glide: Glide,
}

impl Rail {
    /// A rail that reports its scrolls to `host`, the page holding it.
    pub(crate) fn new(host: EntityId) -> Self {
        let mut glide = Glide::default();
        glide.watch(host);
        Self {
            scroll: ScrollHandle::new(),
            glide,
        }
    }

    /// Catches the glide up with its scroller before the frame draws it.
    pub(crate) fn sync(&self) {
        self.glide.sync(&self.scroll);
    }

    /// Puts the rail back at its first card at once, for when it starts showing other cards.
    pub(crate) fn rewind(&self) {
        self.glide.jump(&self.scroll, Point::default());
    }

    /// The rail under its heading: the title with paging arrows beside it while the cards
    /// overflow, the kind pills when the rail has kinds to narrow by, and the cards in a
    /// sideways scroller. `notify` repaints the page holding the rail, which the arrows
    /// need to refresh themselves.
    pub(crate) fn render(
        &self,
        spec: RailSpec,
        window: &Window,
        cx: &mut App,
        notify: &Rc<dyn Fn(&mut App)>,
        draw: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> AnyElement {
        let RailSpec {
            tag,
            place,
            title,
            count,
            tile,
            columns,
            tabs,
        } = spec;
        let tall = Card::tile_height(tile, window, cx);
        let scrolled = self.scroll.clone();
        let glided = self.glide.clone();
        let arrows = match count > columns {
            true => Some(arrows(tag, place, &self.scroll, &self.glide, notify)),
            false => None,
        };

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap_4()
                    .h(head(window, cx))
                    .child(shelf_title(title, window, cx))
                    .children(arrows),
            )
            .children(tabs)
            .child(
                div()
                    .id((tag, place))
                    .w_full()
                    .h(tall)
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll)
                    .on_scroll_wheel(move |event: &ScrollWheelEvent, window, _| {
                        if !sideways(event) {
                            return;
                        }
                        glided.nudge(&scrolled, window);
                    })
                    .child(
                        Deck::new(SharedString::from(format!("{tag}-rail-{place}")))
                            .across()
                            .rows(std::iter::repeat_n(tile, count))
                            .gap(RAIL_GAP)
                            .draw(draw),
                    ),
            )
            .into_any_element()
    }

    /// The rail while its cards are still on their way: the heading over skeleton tiles.
    pub(crate) fn pending(
        title: SharedString,
        tile: Pixels,
        columns: usize,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        let tall = Card::tile_height(tile, window, cx);

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_end()
                    .h(head(window, cx))
                    .child(shelf_title(title, window, cx)),
            )
            .child(
                div()
                    .flex()
                    .w_full()
                    .h(tall)
                    .gap(RAIL_GAP)
                    .overflow_hidden()
                    .children((0..columns).map(|place| {
                        Card::skeleton(("rail-pending", place))
                            .tile(tile)
                            .into_any_element()
                    })),
            )
            .into_any_element()
    }
}

/// What a rail draws: its heading and the cards behind it. `tile` is how wide one card
/// stands and `columns` how many fit across, which is what decides whether the paging
/// arrows show. `tabs` is the tab row, drawn between the heading and the cards.
pub(crate) struct RailSpec {
    pub tag: &'static str,
    pub place: usize,
    pub title: SharedString,
    pub count: usize,
    pub tile: Pixels,
    pub columns: usize,
    pub tabs: Option<AnyElement>,
}

/// The paging arrows of a rail head, which is what tells a crowded rail from a short one.
fn arrows(
    tag: &'static str,
    place: usize,
    scroll: &ScrollHandle,
    glide: &Glide,
    notify: &Rc<dyn Fn(&mut App)>,
) -> AnyElement {
    let at = glide.goal(scroll).x;
    let reach = scroll.max_offset().x;

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .child(
            arrow(
                SharedString::from(format!("{tag}-previous-{place}")),
                false,
                scroll,
                glide,
                notify,
            )
            .disabled(at >= -STEADY),
        )
        .child(
            arrow(
                SharedString::from(format!("{tag}-next-{place}")),
                true,
                scroll,
                glide,
                notify,
            )
            .disabled(reach > Pixels::ZERO && at <= STEADY - reach),
        )
        .into_any_element()
}

fn arrow(
    id: SharedString,
    forward: bool,
    scroll: &ScrollHandle,
    glide: &Glide,
    notify: &Rc<dyn Fn(&mut App)>,
) -> Button {
    let scroll = scroll.clone();
    let glide = glide.clone();
    let notify = notify.clone();

    Button::new(id)
        .small()
        .outline()
        .rounded_full()
        .size(NAV_BUTTON)
        .px_0()
        .icon(match forward {
            true => "icons/chevron-right.svg",
            false => "icons/chevron-left.svg",
        })
        .tooltip(match forward {
            true => "common-next",
            false => "common-previous",
        })
        .on_click(move |_, window, cx| {
            slide(&scroll, &glide, forward, window);
            notify(cx);
        })
}

fn slot(kind: &'static str, place: usize) -> ElementId {
    ElementId::NamedInteger(SharedString::new_static(kind), place as u64)
}

/// Whether a wheel event should glide a rail. Only a notched wheel moving sideways does, since a
/// trackpad scrolls the rail itself and a vertical notch belongs to the page.
fn sideways(event: &ScrollWheelEvent) -> bool {
    !event.delta.precise() && event.delta.pixel_delta(px(1.)).x != Pixels::ZERO
}
