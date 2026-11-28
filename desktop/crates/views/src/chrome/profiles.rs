//! The profile picker at the top right: an avatar that opens a menu to switch, add or edit a
//! profile, and the dialog that names a profile and picks its photo.

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Global, ObjectFit, PathPromptOptions, Pixels,
    Render, Window, div, img, px,
};
use i18n::t;
use router::{Destination, SettingsTab, navigate};
use state::{ProfileEntry, Sonora};
use ui::{ActiveTheme as _, Button, Dismiss, FORM_CONTEXT, Input, Menu, MenuItem, Modal, Submit};

/// The avatar's size in the top bar, as on YouTube Music.
pub(crate) const AVATAR: Pixels = px(32.);
/// The preview's size in the dialog.
const PREVIEW: Pixels = px(72.);

/// A round photo, or the first letter of the name on the accent when there is no photo.
pub(crate) fn avatar(entry: &ProfileEntry, size: Pixels, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let base = div()
        .flex_none()
        .size(size)
        .rounded_full()
        .overflow_hidden();
    match entry.photo.clone() {
        Some(photo) => base
            .child(img(photo).size_full().object_fit(ObjectFit::Cover))
            .into_any_element(),
        None => base
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.progress_bar)
            .text_color(theme.primary_foreground)
            .text_size(size * 0.5)
            .font_weight(gpui::FontWeight::BOLD)
            .child(
                entry
                    .name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default(),
            )
            .into_any_element(),
    }
}

/// The avatar menu: every profile (the current one checked), add, edit, then settings.
pub(crate) fn menu(cx: &App) -> Menu {
    let profiles = Sonora::global(cx).profiles.clone();
    let read = profiles.read(cx);
    let current = read.current_id().to_owned();
    let mut menu = Menu::new("profile-menu");
    for entry in read.all() {
        let id = entry.id.clone();
        let profiles = profiles.clone();
        menu = menu.item(
            MenuItem::new(format!("profile-{}", entry.id), entry.name.clone())
                .checked(entry.id == current)
                .on_click(move |_, _, cx| {
                    profiles.update(cx, |profiles, cx| profiles.switch(&id, cx))
                }),
        );
    }
    menu.item(MenuItem::separator("profile-separator"))
        .item(
            MenuItem::new("profile-add", t!("profile-add"))
                .icon("icons/plus.svg")
                .on_click(|_, window, cx| ProfileEditor::open(None, window, cx)),
        )
        .item(
            MenuItem::new("profile-edit", t!("profile-edit"))
                .icon("icons/pencil.svg")
                .on_click(move |_, window, cx| {
                    ProfileEditor::open(Some(current.clone()), window, cx)
                }),
        )
        .item(MenuItem::separator("profile-settings-separator"))
        .item(
            MenuItem::new("profile-settings", t!("nav-settings"))
                .icon("icons/settings.svg")
                .on_click(|_, _, cx| navigate(Destination::Settings(SettingsTab::General), cx)),
        )
}

/// The add / edit dialog. `editing` is the profile being edited, `None` while adding one.
pub(crate) struct ProfileEditor {
    open: bool,
    editing: Option<String>,
    name: Entity<Input>,
    photo: Option<PathBuf>,
    focus: FocusHandle,
}

struct Installed(Entity<ProfileEditor>);

impl Global for Installed {}

impl ProfileEditor {
    pub fn entity(cx: &mut App) -> Entity<Self> {
        if cx.try_global::<Installed>().is_none() {
            let editor = cx.new(|cx| Self {
                open: false,
                editing: None,
                name: cx.new(|cx| Input::new("profile-name-placeholder", cx)),
                photo: None,
                focus: cx.focus_handle(),
            });
            cx.set_global(Installed(editor));
        }
        cx.global::<Installed>().0.clone()
    }

    pub fn open(editing: Option<String>, window: &mut Window, cx: &mut App) {
        let editor = Self::entity(cx);
        let name = editing
            .as_deref()
            .and_then(|id| {
                let profiles = Sonora::global(cx).profiles.read(cx);
                profiles
                    .all()
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone())
            })
            .unwrap_or_default();
        editor.update(cx, |this, cx| {
            this.open = true;
            this.editing = editing;
            this.photo = None;
            this.name.update(cx, |input, cx| {
                input.set_text(name, cx);
                input.focus(window, cx);
            });
            cx.notify();
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_owned();
        let photo = self.photo.take();
        let profiles = Sonora::global(cx).profiles.clone();
        let editing = self.editing.take();
        profiles.update(cx, |profiles, cx| match editing {
            Some(id) => profiles.edit(&id, &name, photo.as_deref(), cx),
            None => {
                profiles.add(&name, photo.as_deref(), cx);
            }
        });
        self.close(cx);
    }

    fn choose_photo(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.photo = Some(path);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What the preview shows: the photo just picked, else the profile's own.
    fn preview(&self, cx: &App) -> ProfileEntry {
        let profiles = Sonora::global(cx).profiles.read(cx);
        let mut entry = self
            .editing
            .as_deref()
            .and_then(|id| profiles.all().iter().find(|p| p.id == id).cloned())
            .unwrap_or(ProfileEntry {
                id: String::new(),
                name: String::new(),
                photo: None,
            });
        let typed = self.name.read(cx).text().trim().to_owned();
        if !typed.is_empty() {
            entry.name = typed;
        }
        if let Some(photo) = &self.photo {
            entry.photo = Some(photo.clone());
        }
        entry
    }
}

impl Render for ProfileEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let theme = *cx.theme();
        let title = match self.editing {
            Some(_) => t!("profile-edit-title"),
            None => t!("profile-add-title"),
        };
        let preview = self.preview(cx);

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
                this.apply(cx);
            }))
            .child(
                Modal::new("profile-editor", title)
                    .w(theme.metrics.cover * 2.8)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_4()
                            .child(avatar(&preview, PREVIEW, cx))
                            .child(
                                Button::new("profile-photo")
                                    .outline()
                                    .icon("icons/image.svg")
                                    .label(t!("profile-photo-choose"))
                                    .on_click(cx.listener(|this, _, _, cx| this.choose_photo(cx))),
                            ),
                    )
                    .child(self.name.clone())
                    .action(
                        Button::new("profile-cancel")
                            .ghost()
                            .label(t!("common-cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    )
                    .action(
                        Button::new("profile-save")
                            .primary()
                            .label(t!("common-save"))
                            .on_click(cx.listener(|this, _, _, cx| this.apply(cx))),
                    )
                    .on_dismiss(cx.listener(|this, _, _, cx| this.close(cx))),
            )
            .into_any_element()
    }
}
