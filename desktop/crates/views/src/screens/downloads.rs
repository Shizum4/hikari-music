use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, Pixels, Render, ScrollHandle, Window, div};
use i18n::t;
use music::Track;
use state::{Downloads, Playback};
use ui::{
    ActiveTheme as _, Listing as _, Scrollbar, Scroller, TableDelegate, TableEvent, TableState,
    table, vacant,
};

use crate::shared::cells;
use crate::shared::hero::{HeroMetaStrip, PageHero};
use crate::shared::page;
use crate::shared::tracks::{DOWNLOAD_COLUMNS, TrackSource, Tracks, drop_picked};

/// The download queue: what is waiting or under way, then what finished this run.
struct DownloadTracks(Entity<Downloads>);

impl Tracks for DownloadTracks {
    fn tracks<'a>(&self, cx: &'a App) -> &'a [Track] {
        self.0.read(cx).listing()
    }

    fn is_loading(&self, _cx: &App) -> bool {
        false
    }
}

pub(crate) struct DownloadsView {
    downloads: Entity<Downloads>,
    playback: Entity<Playback>,
    width: Pixels,
    scrollbar: Entity<Scrollbar>,
    table: Entity<TableState<TrackSource>>,
}

impl DownloadsView {
    pub(crate) fn new(
        downloads: Entity<Downloads>,
        playback: Entity<Playback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let width = cells::content_width(window, Pixels::ZERO, cx);
        let id = cx.entity_id();
        let scrollbar = cx.new(|_| Scrollbar::new(ScrollHandle::new()).watching(id));
        let scroll = scrollbar.read(cx).scroll().clone();
        let table = cx.new(|cx| {
            let menu = cx.new(|_| Scrollbar::inset().watching(id));
            let source = TrackSource::new(
                DOWNLOAD_COLUMNS,
                DownloadTracks(downloads.clone()),
                playback.clone(),
                menu,
                cx,
            )
            .with_downloads(downloads.clone())
            .table(cx.weak_entity());
            TableState::new(TableDelegate::new(source, width, cx), cx).follow(scroll)
        });

        cx.observe(&downloads, |this, _, cx| {
            this.table.rebuild(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&playback, |this, _, cx| {
            this.table.refresh(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&table, |this, _, event, cx| match event {
            TableEvent::DoubleClicked(display) => {
                page::play(&this.table, &this.playback, *display, cx);
            }
            TableEvent::Activated(display) => {
                page::play_or_toggle(&this.table, &this.playback, *display, cx);
            }
            TableEvent::Removed => drop_picked(&this.table, cx),
            _ => {}
        })
        .detach();

        Self {
            downloads,
            playback,
            width,
            scrollbar,
            table,
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.downloads.read(cx).listing().len();
        let strip = HeroMetaStrip::new().text(t!("count-songs", count = count));

        PageHero::new("downloads-hero", t!("nav-downloads"))
            .fallback("icons/download.svg")
            .accent()
            .meta(strip)
            .into_any_element()
    }
}

impl Render for DownloadsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.table.claim(cx);
        let inset = cx.theme().metrics.inset;
        let width = cells::content_width(window, Pixels::ZERO, cx);
        if (width - self.width).abs() >= gpui::px(0.5) {
            self.width = width;
            self.table.set_width(width, cx);
        }

        let scroll = self.scrollbar.read(cx).scroll().clone();
        let viewport = page::viewport(&scroll, inset, window);
        self.table
            .update(cx, |table, _| table.set_viewport(viewport));

        let note = match self.table.row_count(cx) {
            0 => Some(t!("downloading-empty")),
            _ => None,
        };
        Scroller::new("downloads-page", &self.scrollbar)
            .pt(inset)
            .pb(inset)
            .child(div().px(inset).child(self.header(cx)))
            .child(table(&self.table))
            .when_some(note, |this, note| this.child(vacant(note, cx)))
            .into_any_element()
    }
}
