use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, Pixels, RenderOnce, Window, div, px};
use music::Album;
use state::Playback;
use ui::Card;

use crate::shared::cards;

/// YouTube Music's grids: 24 px between items, which stretch to fill the row. A 1148 px
/// column (a 1600 px window) holds six 171 px items, an 828 px one five 146 px items.
pub(crate) const CARD_MIN: Pixels = px(160.);
pub(crate) const CARD_MAX: Pixels = px(240.);
const CARD_GAP: Pixels = px(24.);
/// The narrowest item a carousel shelf keeps before it drops a column, and the most columns
/// it shows at once.
pub(crate) const ROOMY_CARD: Pixels = px(140.);
pub(crate) const ROOMY_GAP: Pixels = px(24.);
const ROOMY_COLUMNS: usize = 6;

#[derive(Clone, Copy)]
pub(crate) struct CardLayout {
    pub(crate) columns: usize,
    pub(crate) card: Pixels,
    pub(crate) gap: Pixels,
}

impl CardLayout {
    fn new(available: Pixels) -> Self {
        Self::packed(available, CARD_MIN, CARD_MAX)
    }

    /// A carousel shelf: up to six items stretched across the column, as YouTube Music lays
    /// its shelves out at every width it was measured at.
    pub(crate) fn roomy(available: Pixels) -> Self {
        let columns = (((available + ROOMY_GAP) / (ROOMY_CARD + ROOMY_GAP))
            .floor()
            .max(1.) as usize)
            .min(ROOMY_COLUMNS);
        let count = columns as f32;

        Self {
            columns,
            card: ((available - ROOMY_GAP * (count - 1.)) / count).floor(),
            gap: ROOMY_GAP,
        }
    }

    fn packed(available: Pixels, min: Pixels, max: Pixels) -> Self {
        let available = available.max(min);
        let columns = (((available + CARD_GAP) / (min + CARD_GAP)).floor().max(1.)) as usize;
        let count = columns as f32;
        let spread = available - CARD_GAP * (count - 1.);
        let card = (spread / count).min(max).floor();
        let gap = match columns > 1 {
            true => ((available - card * count) / (count - 1.)).floor(),
            false => Pixels::ZERO,
        };

        Self { columns, card, gap }
    }
}

#[derive(IntoElement)]
pub(crate) struct CardGrid {
    layout: CardLayout,
    cards: Vec<AnyElement>,
}

impl CardGrid {
    pub(crate) fn new(available: Pixels) -> Self {
        Self {
            layout: CardLayout::new(available),
            cards: Vec::new(),
        }
    }

    pub(crate) fn layout(available: Pixels) -> CardLayout {
        CardLayout::new(available)
    }

    pub(crate) fn children(mut self, cards: impl IntoIterator<Item = AnyElement>) -> Self {
        self.cards.extend(cards);
        self
    }
}

impl RenderOnce for CardGrid {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .w_full()
            .gap_x(self.layout.gap)
            .children(self.cards)
    }
}

#[derive(IntoElement)]
pub(crate) struct AlbumGrid {
    id: &'static str,
    layout: CardLayout,
    albums: Vec<(usize, Album)>,
    playback: Entity<Playback>,
}

impl AlbumGrid {
    pub(crate) fn new(
        id: &'static str,
        available: Pixels,
        albums: impl IntoIterator<Item = (usize, Album)>,
        playback: Entity<Playback>,
    ) -> Self {
        Self {
            id,
            layout: CardLayout::new(available),
            albums: albums.into_iter().collect(),
            playback,
        }
    }
}

impl RenderOnce for AlbumGrid {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            layout,
            albums,
            playback,
        } = self;
        let cards = albums.into_iter().map(|(index, album)| {
            album_card(id, index, &album, &playback, layout.card, cx).into_any_element()
        });

        div()
            .flex()
            .flex_wrap()
            .w_full()
            .gap_x(layout.gap)
            .gap_y_6()
            .children(cards)
    }
}

fn album_card(
    id: &'static str,
    index: usize,
    album: &Album,
    playback: &Entity<Playback>,
    width: Pixels,
    cx: &App,
) -> Card {
    cards::album_card((id, index), album, playback, cx)
        .tile(width)
        .flat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_stays_within_its_bounds() {
        for width in (160..2400).step_by(3) {
            let layout = CardLayout::new(px(width as f32));
            assert!(layout.card <= CARD_MAX, "{width} yielded {:?}", layout.card);
            assert!(layout.card >= CARD_MIN, "{width} yielded {:?}", layout.card);
        }
    }

    #[test]
    fn a_row_never_outgrows_the_space_it_was_given() {
        for width in (160..2400).step_by(3) {
            let available = px(width as f32);
            let layout = CardLayout::new(available);
            let count = layout.columns as f32;
            let used = layout.card * count + layout.gap * (count - 1.);
            assert!(used <= available, "{width} packed {used:?}");
        }
    }

    #[test]
    fn cards_never_touch() {
        for width in (160..2400).step_by(3) {
            let layout = CardLayout::new(px(width as f32));
            if layout.columns > 1 {
                assert!(layout.gap >= CARD_GAP, "{width} yielded {:?}", layout.gap);
            }
        }
    }

    #[test]
    fn slack_goes_to_the_gaps_once_the_cards_are_capped() {
        // two columns that would each be wider than the cap, short of room for a third
        let layout = CardLayout::new(CARD_MAX * 2. + CARD_GAP + px(16.));

        assert_eq!(layout.card, CARD_MAX);
        assert!(layout.gap > CARD_GAP);
    }

    #[test]
    fn shelves_match_youtube_music() {
        // (column width, items, item width) measured on music.youtube.com
        for (width, columns, card) in [(828., 5, 146.), (1148., 6, 171.), (1468., 6, 224.)] {
            let layout = CardLayout::roomy(px(width));
            assert_eq!(layout.columns, columns, "{width}");
            assert_eq!(layout.card, px(card), "{width}");
            assert_eq!(layout.gap, ROOMY_GAP);
        }
    }

    #[test]
    fn a_single_column_has_no_gap() {
        let layout = CardLayout::new(CARD_MIN);
        assert_eq!(layout.gap, Pixels::ZERO);
    }
}
