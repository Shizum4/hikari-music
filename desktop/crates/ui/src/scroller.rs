use gpui::prelude::*;
use gpui::{
    AnyElement, App, Div, ElementId, Entity, Interactivity, MouseButton, MouseMoveEvent, Pixels,
    ScrollWheelEvent, StyleRefinement, Window, div, px,
};

use crate::button::Button;
use crate::glass::{blurring, glass};
use crate::scrollbar::{Scrollbar, activate_middle_scroll, cancel_middle_scroll};
use crate::theme::ActiveTheme as _;

const REACH: f32 = 3.;
const PERCH: Pixels = px(12.);

#[derive(IntoElement)]
pub struct Scroller {
    base: Div,
    id: ElementId,
    bar: Entity<Scrollbar>,
    children: Vec<AnyElement>,
    present_surface: bool,
    owns_scroll: bool,
}

impl Scroller {
    #[track_caller]
    pub fn new(id: impl Into<ElementId>, bar: &Entity<Scrollbar>) -> Self {
        Self {
            base: div(),
            id: id.into(),
            bar: bar.clone(),
            children: Vec::new(),
            present_surface: true,
            owns_scroll: true,
        }
    }

    #[track_caller]
    pub fn listing(id: impl Into<ElementId>, bar: &Entity<Scrollbar>) -> Self {
        Self {
            owns_scroll: false,
            ..Self::new(id, bar)
        }
    }

    pub fn manual_presentation(mut self) -> Self {
        self.present_surface = false;
        self
    }
}

impl Styled for Scroller {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Scroller {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl ParentElement for Scroller {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Scroller {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            mut base,
            id,
            bar,
            children,
            present_surface,
            owns_scroll,
        } = self;

        let scroll = bar.read(cx).scroll().clone();
        let overrides = std::mem::take(base.style());
        bar.read(cx).sync();
        let presentation = bar.read(cx).presentation();
        let gliding = bar.clone();

        let mut surface = middle_scroll(base, &bar)
            .id(id)
            .size_full()
            .when(owns_scroll, |surface| {
                surface
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
            })
            .on_scroll_wheel(move |event: &ScrollWheelEvent, window, cx| {
                match event.delta.precise() {
                    true => gliding.update(cx, |bar, _| bar.stirred()),
                    false => gliding.update(cx, |bar, _| bar.nudge(window)),
                }
            })
            .children(children);

        surface.style().refine(&overrides);
        if present_surface {
            surface = surface.layer_translate(presentation);
        }

        div()
            .relative()
            .size_full()
            .min_h_0()
            .child(surface)
            .child(bar)
    }
}

pub fn middle_scroll(surface: Div, bar: &Entity<Scrollbar>) -> Div {
    surface
        .capture_any_mouse_down({
            let gliding = bar.clone();
            move |event, window, cx| {
                if event.button == MouseButton::Middle {
                    let started = gliding.update(cx, |bar, cx| {
                        bar.middle_scroll_start(event.position, window, cx)
                    });
                    if started {
                        activate_middle_scroll(&gliding, cx);
                    } else {
                        cancel_middle_scroll(cx);
                    }
                    window.refresh();
                    cx.stop_propagation();
                } else if event.button == MouseButton::Left {
                    if cancel_middle_scroll(cx) {
                        window.refresh();
                        cx.stop_propagation();
                    }
                } else if cancel_middle_scroll(cx) {
                    window.refresh();
                    cx.stop_propagation();
                }
            }
        })
        .on_mouse_move({
            let gliding = bar.clone();
            move |event: &MouseMoveEvent, window, cx| {
                gliding.update(cx, |bar, cx| {
                    bar.middle_scroll_move(event.position, window, cx)
                });
            }
        })
}

pub fn perched(button: Button, cx: &App) -> Div {
    let theme = *cx.theme();
    let button = match blurring(cx) {
        true => glass(button, cx),
        false => button.bg(theme.popover),
    };

    div()
        .absolute()
        .bottom(PERCH)
        .w_full()
        .flex()
        .justify_center()
        .child(
            div().flex().flex_none().block_mouse_except_scroll().child(
                button
                    .ghost()
                    .small()
                    .rounded_full()
                    .border_1()
                    .border_color(theme.border),
            ),
        )
}

pub fn perch_room(cx: &App) -> Pixels {
    PERCH * 2. + cx.theme().metrics.control_small
}

pub fn return_top(id: impl Into<ElementId>, bar: &Entity<Scrollbar>, cx: &App) -> Option<Div> {
    return_to(id, bar, Pixels::ZERO, "nav-return-top", cx)
}

pub fn return_to(
    id: impl Into<ElementId>,
    bar: &Entity<Scrollbar>,
    goal: Pixels,
    tooltip: &'static str,
    cx: &App,
) -> Option<Div> {
    let viewport = bar.read(cx).viewport();
    let reach = (cx.theme().metrics.list_row * REACH).min(viewport / 2.);
    if viewport <= Pixels::ZERO || (bar.read(cx).offset() - goal).abs() < reach {
        return None;
    }
    let bar = bar.clone();

    Some(perched(
        Button::new(id)
            .secondary()
            .icon("icons/undo-2.svg")
            .tooltip(tooltip)
            .on_click(move |_, window, cx| {
                bar.update(cx, |bar, _| bar.aim(-goal, window));
            }),
        cx,
    ))
}
