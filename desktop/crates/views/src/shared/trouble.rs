use gpui::{App, ClickEvent, ElementId, SharedString, Window};
use i18n::t;
use state::Network;
use ui::{Button, Vacancy};

/// Whether a page built from `id` cannot be read at all because the network is gone. A local
/// id never is, since nothing about it leaves the machine.
pub(crate) fn unreachable(id: &str, cx: &App) -> bool {
    !music::is_local_id(id) && Network::lost(cx)
}

/// The page-filling state for a screen that cannot load, with a button that tries again.
/// `reason` is what a load came back with, or `None` when the app already knows the network is
/// gone and the screen never tried. A reason that reads as a lost connection becomes the same
/// No connection state; anything else keeps its own text under `label`, which is why every
/// caller passes the caption for its own page rather than one shared line.
pub(crate) fn lost(
    id: impl Into<ElementId>,
    label: SharedString,
    reason: Option<&str>,
    retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Vacancy {
    let vacancy = match reason.filter(|reason| !music::trouble::offline(reason)) {
        None => Vacancy::new(t!("trouble-offline"))
            .detail(t!("trouble-offline-detail"))
            .icon("icons/wifi-off.svg"),
        Some(reason) => Vacancy::new(label)
            .detail(SharedString::from(reason.to_owned()))
            .icon("icons/circle-alert.svg"),
    };

    vacancy.action(
        Button::new(id)
            .label(t!("trouble-retry"))
            .icon("icons/refresh-cw.svg")
            .outline()
            .on_click(retry),
    )
}
