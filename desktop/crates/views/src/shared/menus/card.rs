use gpui::prelude::*;
use gpui::{App, Context, Entity, Global, MouseDownEvent, Pixels, Point, Window, div};
use state::Playback;
use ui::{Popup, Scrollbar};

use crate::shared::menus::{Item, ItemMenu};

pub(crate) struct CardMenu {
    menus: ItemMenu,
    open: Option<Opened>,
}

struct Opened {
    item: Item,
    playback: Entity<Playback>,
    at: Point<Pixels>,
}

struct Installed(Entity<CardMenu>);

impl Global for Installed {}

impl CardMenu {
    pub fn entity(cx: &mut App) -> Entity<Self> {
        if cx.try_global::<Installed>().is_none() {
            let menu = cx.new(|cx: &mut Context<Self>| {
                let host = cx.entity_id();
                let scrollbar = cx.new(|_| Scrollbar::inset().watching(host));
                Self {
                    menus: ItemMenu::new(scrollbar, cx),
                    open: None,
                }
            });
            cx.set_global(Installed(menu));
        }
        cx.global::<Installed>().0.clone()
    }

    pub(crate) fn opener(
        item: Item,
        playback: Entity<Playback>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        move |event, _, cx| {
            let opened = Opened {
                item: item.clone(),
                playback: playback.clone(),
                at: event.position,
            };
            Self::entity(cx).update(cx, |this, cx| {
                this.menus.reset(cx);
                this.open = Some(opened);
                cx.notify();
            });
        }
    }
}

impl Render for CardMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(open) = &self.open else {
            return div();
        };
        let menu = open
            .item
            .menu(&self.menus, open.playback.clone(), false, cx);

        div().child(
            Popup::new(open.at, menu).on_close(cx.listener(|this, _, _, cx| {
                this.open = None;
                cx.notify();
            })),
        )
    }
}
