use gpui::{App, ClickEvent, ElementId, SharedString, Window};
use i18n::t;
use state::Network;
use ui::{Button, Vacancy};

pub(crate) fn unreachable(id: &str, cx: &App) -> bool {
    !music::is_local_id(id) && Network::lost(cx)
}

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
