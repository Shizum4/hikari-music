//! The Listen Together dialog: start a room or join one by its code, then see the code to
//! share and who is listening. The room itself lives in `state::Together`.

use gpui::prelude::*;
use gpui::{App, Context, Entity, FocusHandle, Global, Render, Window, div};
use i18n::t;
use state::{Sonora, TogetherRoom};
use ui::{ActiveTheme as _, Button, Dismiss, FORM_CONTEXT, Input, Modal, Submit, Text};

/// The length of a room code, as the hub makes them.
const CODE: usize = 6;

pub(crate) struct TogetherDialog {
    open: bool,
    code: Entity<Input>,
    focus: FocusHandle,
}

struct Installed(Entity<TogetherDialog>);

impl Global for Installed {}

impl TogetherDialog {
    pub fn entity(cx: &mut App) -> Entity<Self> {
        if cx.try_global::<Installed>().is_none() {
            let together = Sonora::global(cx).together.clone();
            let dialog = cx.new(|cx| {
                cx.observe(&together, |_, _, cx| cx.notify()).detach();
                let code = cx.new(|cx| Input::new("together-code-placeholder", cx));
                // the Join button follows what is typed
                cx.observe(&code, |_, _, cx| cx.notify()).detach();
                Self {
                    open: false,
                    code,
                    focus: cx.focus_handle(),
                }
            });
            cx.set_global(Installed(dialog));
        }
        cx.global::<Installed>().0.clone()
    }

    pub fn open(window: &mut Window, cx: &mut App) {
        let dialog = Self::entity(cx);
        dialog.update(cx, |this, cx| {
            this.open = true;
            this.code.update(cx, |input, cx| {
                input.set_text(String::new(), cx);
                input.focus(window, cx);
            });
            cx.notify();
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }

    /// Joins the typed code, or opens a new room when `fresh`.
    fn join(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let code = match fresh {
            true => String::new(),
            false => self.typed(cx),
        };
        if !fresh && code.chars().count() != CODE {
            return;
        }
        let together = Sonora::global(cx).together.clone();
        together.update(cx, |together, cx| together.join(&code, cx));
    }

    fn typed(&self, cx: &App) -> String {
        self.code.read(cx).text().trim().to_ascii_uppercase()
    }
}

impl Render for TogetherDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let theme = *cx.theme();
        let small = theme.text(Text::Small);
        let muted = theme.muted_foreground;
        let room = Sonora::global(cx).together.read(cx).room().clone();
        let joinable = self.typed(cx).chars().count() == CODE;

        let modal = Modal::new("together", t!("together-title"))
            .w(theme.metrics.cover * 2.8)
            .on_dismiss(cx.listener(|this, _, _, cx| this.close(cx)));
        let modal = match room {
            TogetherRoom::In { code, members } => modal
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(small)
                                .text_color(muted)
                                .child(t!("together-share")),
                        )
                        .child(div().text_size(theme.text(Text::Display)).child(code)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(small)
                                .text_color(muted)
                                .child(t!("together-members", count = members.len() as i64)),
                        )
                        .children(members.into_iter().map(|name| div().child(name))),
                )
                .action(
                    Button::new("together-leave")
                        .ghost()
                        .label(t!("together-leave"))
                        .on_click(cx.listener(|_, _, _, cx| {
                            let together = Sonora::global(cx).together.clone();
                            together.update(cx, |together, cx| together.leave(cx));
                        })),
                )
                .action(
                    Button::new("together-done")
                        .primary()
                        .label(t!("together-done"))
                        .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                ),
            TogetherRoom::Joining => modal
                .child(div().text_color(muted).child(t!("together-joining")))
                .action(
                    Button::new("together-cancel")
                        .ghost()
                        .label(t!("common-cancel"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let together = Sonora::global(cx).together.clone();
                            together.update(cx, |together, cx| together.leave(cx));
                            this.close(cx);
                        })),
                ),
            TogetherRoom::Out | TogetherRoom::Failed(_) => {
                let failed = match &room {
                    TogetherRoom::Failed(reason) => Some(reason.clone()),
                    _ => None,
                };
                modal
                    .child(
                        div()
                            .text_size(small)
                            .text_color(muted)
                            .child(t!("together-detail")),
                    )
                    .when_some(failed, |modal, reason| {
                        modal.child(
                            div()
                                .text_size(small)
                                .text_color(theme.danger)
                                .child(reason),
                        )
                    })
                    .child(self.code.clone())
                    .action(
                        Button::new("together-join")
                            .ghost()
                            .label(t!("together-join"))
                            .disabled(!joinable)
                            .on_click(cx.listener(|this, _, _, cx| this.join(false, cx))),
                    )
                    .action(
                        Button::new("together-start")
                            .primary()
                            .label(t!("together-start"))
                            .on_click(cx.listener(|this, _, _, cx| this.join(true, cx))),
                    )
            }
        };

        div()
            .absolute()
            .inset_0()
            .key_context(FORM_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| {
                cx.stop_propagation();
                this.close(cx);
            }))
            .on_action(cx.listener(|this, _: &Submit, _, cx| {
                cx.stop_propagation();
                // Enter joins the typed code; with no code it does nothing
                this.join(false, cx);
            }))
            .child(modal)
            .into_any_element()
    }
}
