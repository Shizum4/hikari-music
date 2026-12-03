use std::collections::HashSet;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, Pixels, Render, ScrollHandle, Window, div};
use i18n::t;
use music::Track;
use state::{Downloads, Playback};
use ui::{
    ActiveTheme as _, Button, Listing as _, Scrollbar, Scroller, TableDelegate, TableEvent,
    TableState, table, vacant,
};

use crate::shared::cells;
use crate::shared::hero::{HeroMetaStrip, PageHero};
use crate::shared::page;
use crate::shared::tracks::{DOWNLOAD_COLUMNS, TrackSource, Tracks};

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
    rows: Vec<Option<String>>,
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
            .with_download_labels()
            .table(cx.weak_entity());
            TableState::new(TableDelegate::new(source, width, cx), cx).follow(scroll)
        });

        cx.observe(&downloads, |this, downloads, cx| {
            let selected: HashSet<_> = this.picked(cx).into_iter().collect();
            let rows = downloads
                .read(cx)
                .listing()
                .iter()
                .map(|track| track.id.clone())
                .collect::<Vec<_>>();
            let picked = rows
                .iter()
                .enumerate()
                .filter_map(|(index, id)| {
                    id.as_ref()
                        .filter(|id| selected.contains(*id))
                        .map(|_| index)
                })
                .collect();
            this.rows = rows;
            this.table.update(cx, |table, cx| {
                table.delegate_mut().restore_picked(picked);
                table.rebuild(cx);
            });
            cx.notify();
        })
        .detach();
        cx.observe(&playback, |this, _, cx| {
            this.table.refresh(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&table, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&table, |this, _, event, cx| match event {
            TableEvent::DoubleClicked(display) => {
                page::play(&this.table, &this.playback, *display, cx);
            }
            TableEvent::Activated(display) => {
                page::play_or_toggle(&this.table, &this.playback, *display, cx);
            }
            TableEvent::Removed => this.cancel_picked(cx),
            _ => {}
        })
        .detach();

        let rows = downloads
            .read(cx)
            .listing()
            .iter()
            .map(|track| track.id.clone())
            .collect();
        Self {
            downloads,
            rows,
            playback,
            width,
            scrollbar,
            table,
        }
    }

    fn picked(&self, cx: &App) -> Vec<String> {
        self.table
            .read(cx)
            .delegate()
            .picked()
            .into_iter()
            .filter_map(|row| self.rows.get(row).cloned().flatten())
            .collect()
    }

    fn cancel_picked(&self, cx: &mut App) {
        let ids = self.picked(cx);
        self.downloads
            .update(cx, |downloads, cx| downloads.cancel(&ids, cx));
    }

    fn retry_picked(&self, cx: &mut App) {
        let ids = self.picked(cx);
        let downloads = self.downloads.read(cx);
        let tracks = downloads
            .listing()
            .iter()
            .filter(|track| {
                track
                    .id
                    .as_ref()
                    .is_some_and(|id| ids.contains(id) && downloads.failed_in_queue(id))
            })
            .cloned()
            .collect();
        self.downloads
            .update(cx, |downloads, cx| downloads.download(tracks, true, cx));
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let downloads = self.downloads.read(cx);
        let selected = self.picked(cx);
        let can_cancel = selected
            .iter()
            .any(|id| downloads.is_downloading(id) || downloads.failed_in_queue(id));
        let can_retry = selected.iter().any(|id| downloads.failed_in_queue(id));
        let count = downloads.listing().len();
        let strip = HeroMetaStrip::new().text(t!("count-songs", count = count));

        PageHero::new("downloads-hero", t!("nav-downloads"))
            .fallback("icons/download.svg")
            .accent()
            .meta(strip)
            .actions(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("cancel-downloads")
                            .outline()
                            .label(t!("downloading-cancel-selected"))
                            .disabled(!can_cancel)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_picked(cx))),
                    )
                    .child(
                        Button::new("retry-downloads")
                            .outline()
                            .label(t!("downloading-retry-selected"))
                            .disabled(!can_retry)
                            .on_click(cx.listener(|this, _, _, cx| this.retry_picked(cx))),
                    ),
            )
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
