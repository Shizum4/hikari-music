use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Render, Window, div, px, svg};
use i18n::t;
use router::{Destination, SettingsTab, navigate};
use state::{Sonora, UpdateState, Updates};
use ui::{ActiveTheme as _, Button, Text};

const ICON: Pixels = px(18.);
const REACH: Pixels = px(340.);

/// Surfaces the updater without taking over the current page.
pub(crate) struct UpdateNotice {
    updates: Entity<Updates>,
}

impl UpdateNotice {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let updates = Sonora::global(cx).updates.clone();
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        Self { updates }
    }
}

impl Render for UpdateNotice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = self.updates.read(cx);
        if let Some(release) = updates.prompt(cx).cloned() {
            return prompt(&release, cx);
        }
        let updates = self.updates.read(cx);
        if !updates.notice() {
            return div();
        }

        let (title, detail, action) = match updates.state() {
            // answered by the prompt: Home and Settings keep offering it
            UpdateState::Offered(_) => return div(),
            UpdateState::Ready { hub_restarted } => (
                t!("update-ready"),
                if *hub_restarted {
                    t!("update-ready-detail")
                } else {
                    t!("update-hub-failed")
                },
                Button::new("update-restart")
                    .label(t!("update-restart"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.updates.update(cx, |updates, cx| updates.restart(cx));
                    })),
            ),
            UpdateState::Failed => (
                t!("update-failed"),
                t!("update-failed-detail"),
                Button::new("update-settings")
                    .label(t!("settings-tab-updates"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.updates.update(cx, |updates, cx| updates.dismiss(cx));
                        navigate(Destination::Settings(SettingsTab::Updates), cx);
                    })),
            ),
            _ => return div(),
        };
        let theme = *cx.theme();

        div()
            .absolute()
            .top(theme.metrics.pad)
            .left(theme.metrics.pad)
            .w(REACH)
            .flex()
            .flex_col()
            .gap_2()
            .p(theme.metrics.pad)
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .bg(theme.popover)
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        svg()
                            .path(icons::path("icons/refresh-cw.svg"))
                            .size(ICON)
                            .flex_none()
                            .text_color(theme.primary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        Button::new("update-dismiss")
                            .ghost()
                            .small()
                            .icon("icons/x.svg")
                            .tooltip("common-dismiss")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.updates.update(cx, |updates, cx| updates.dismiss(cx));
                            })),
                    ),
            )
            .child(
                div()
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground)
                    .child(detail),
            )
            .child(div().flex().justify_end().child(action.primary().small()))
    }
}

/// The once-per-version update prompt over the page, like the Android splash: Update installs,
/// Later leaves the offer on Home and in Settings.
fn prompt(release: &state::Release, cx: &mut Context<UpdateNotice>) -> gpui::Div {
    let theme = *cx.theme();
    let lines = release.highlights.iter().map(|line| {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(line.title.clone()),
            )
            .child(
                div()
                    .text_size(theme.text(Text::Small))
                    .text_color(theme.muted_foreground)
                    .child(line.text.clone()),
            )
    });
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::black().opacity(0.5))
        .occlude()
        .child(
            div()
                .w(px(420.))
                .flex()
                .flex_col()
                .gap_3()
                .p(theme.metrics.pad * 2.)
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .shadow_md()
                .bg(theme.popover)
                .text_color(theme.foreground)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            svg()
                                .path(icons::path("icons/refresh-cw.svg"))
                                .size(ICON)
                                .flex_none()
                                .text_color(theme.primary),
                        )
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(t!("update-available", version = release.version.as_str())),
                        ),
                )
                .child(
                    div()
                        .text_size(theme.text(Text::Small))
                        .text_color(theme.muted_foreground)
                        .child(t!("update-detail", running = Updates::version())),
                )
                .children(lines)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(Button::new("update-later").label(t!("update-later")).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.updates.update(cx, |updates, cx| updates.later(cx));
                            }),
                        ))
                        .child(
                            Button::new("update-now")
                                .label(t!("update-now"))
                                .primary()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.updates.update(cx, |updates, cx| {
                                        updates.later(cx);
                                        updates.install(cx);
                                    });
                                })),
                        ),
                ),
        )
}
