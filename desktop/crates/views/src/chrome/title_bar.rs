#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use gpui::Decorations;
use gpui::prelude::*;
use gpui::{AnyElement, Window, div, px};
use gpui::{
    AnyView, Context, Entity, EventEmitter, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Render,
};
use ui::TrafficLightControls;
use ui::WindowControls;
use ui::{ActiveTheme as _, Button};

use router::Navigation;
use state::{AppSettings, Sonora};

/// YouTube Music's top bar height, the room its logo zone takes, its search field's widest
/// and the logo mark's size.
const TOP_BAR: Pixels = px(64.);
const LEFT_ZONE: Pixels = px(240.);
const SEARCH_WIDTH: Pixels = px(480.);
const LOGO: Pixels = px(28.);

const SYSTEM_ZOOMS: bool = cfg!(target_os = "windows");

#[cfg(target_os = "macos")]
const TITLE_BAR_LEFT_INSET: f32 = 74.;
#[cfg(not(target_os = "macos"))]
const TITLE_BAR_LEFT_INSET: f32 = 16.;

#[derive(Clone, PartialEq)]
pub(crate) struct TitleBarOptions {
    pub navigation: bool,
    pub sidebar_open: bool,
    pub sidebar_right: Option<bool>,
    pub offset: Pixels,
    pub border: bool,
    pub content: Option<AnyView>,
    /// Lets the fullscreen ambient background show through behind the controls.
    pub transparent: bool,
}

impl Default for TitleBarOptions {
    fn default() -> Self {
        Self {
            navigation: false,
            sidebar_open: false,
            sidebar_right: None,
            offset: Pixels::ZERO,
            border: true,
            content: None,
            transparent: false,
        }
    }
}

pub(crate) enum TitleBarEvent {
    ToggleSidebar,
}

pub(crate) struct TitleBar {
    navigation: Entity<Navigation>,
    settings: Entity<AppSettings>,
    options: TitleBarOptions,
    grabbed: bool,
    /// Where the profile menu opened, while it is open.
    profile_menu: Option<gpui::Point<Pixels>>,
}

impl EventEmitter<TitleBarEvent> for TitleBar {}

impl TitleBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let navigation = router::trail(cx);
        let settings = Sonora::global(cx).settings.clone();

        cx.observe(&navigation, |_, _, cx| cx.notify()).detach();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        let profiles = Sonora::global(cx).profiles.clone();
        cx.observe(&profiles, |_, _, cx| cx.notify()).detach();
        Self {
            navigation,
            settings,
            options: TitleBarOptions::default(),
            grabbed: false,
            profile_menu: None,
        }
    }

    pub fn set_options(&mut self, options: TitleBarOptions, cx: &mut Context<Self>) {
        if self.options == options {
            return;
        }
        self.options = options;
        cx.notify();
    }

    fn history(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = cx.theme().sidebar_accent;
        let navigation = self.navigation.read(cx);
        let (can_back, can_forward) = (navigation.can_go_back(), navigation.can_go_forward());
        let back = self.navigation.clone();
        let forward = self.navigation.clone();

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new("history-back")
                    .ghost()
                    .icon("icons/chevron-left.svg")
                    .tooltip("nav-back")
                    .disabled(!can_back)
                    .size_8()
                    .px_0()
                    .when(can_back, |button| {
                        button
                            .hover(move |style| style.bg(hover))
                            .active(move |style| style.bg(hover))
                    })
                    .on_click(move |_, _, cx| {
                        back.update(cx, |navigation, cx| navigation.back(cx))
                    }),
            )
            .child(
                Button::new("history-forward")
                    .ghost()
                    .icon("icons/chevron-right.svg")
                    .tooltip("nav-forward")
                    .disabled(!can_forward)
                    .size_8()
                    .px_0()
                    .when(can_forward, |button| {
                        button
                            .hover(move |style| style.bg(hover))
                            .active(move |style| style.bg(hover))
                    })
                    .on_click(move |_, _, cx| {
                        forward.update(cx, |navigation, cx| navigation.forward(cx))
                    }),
            )
    }

    fn toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new("sidebar-toggle")
                    .ghost()
                    .flex()
                    .small()
                    .icon("icons/menu.svg")
                    .icon_large()
                    .size_10()
                    .px_0()
                    .rounded_full()
                    .tooltip("nav-sidebar")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TitleBarEvent::ToggleSidebar))),
            )
    }
}

impl TitleBar {
    /// Hikari Music's mark and name, where YouTube Music has its logo.
    fn logo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .child(
                gpui::svg()
                    .path(icons::path("icons/hikari-music.svg"))
                    .size(LOGO)
                    .text_color(theme.progress_bar),
            )
            .child(
                div()
                    .text_size(theme.text(ui::Text::Large))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme.foreground)
                    .child(i18n::t!("app-name")),
            )
    }

    /// The search field, shared with the results page.
    fn search(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let field = crate::screens::search::SearchField::get(cx)?;
        Some(
            div()
                .flex()
                .flex_1()
                .max_w(SEARCH_WIDTH)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(field),
        )
    }

    /// The current profile's avatar; a click opens the profile menu under it.
    fn avatar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = state::Sonora::global(cx)
            .profiles
            .read(cx)
            .current()
            .clone();
        div()
            .id("profile-avatar")
            .flex_none()
            .occlude()
            .cursor_pointer()
            .rounded_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.profile_menu = match this.profile_menu {
                        Some(_) => None,
                        None => Some(event.position),
                    };
                    cx.notify();
                }),
            )
            .child(super::profiles::avatar(
                &current,
                super::profiles::AVATAR,
                cx,
            ))
    }
}

impl Render for TitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let height = match self.options.navigation {
            true => ui::snapped(TOP_BAR, window),
            false => ui::snapped(theme.metrics.title_bar, window),
        };
        let navigation = self.options.navigation;
        let offset = match navigation {
            true => self.options.offset,
            false => Pixels::ZERO,
        };
        let content = self.options.content.clone();
        // the middle row's gap sits between the history buttons and the search
        let search_lead = (crate::chrome::Chrome::gutter(window, cx) - theme.zoomed(6.) - theme.zoomed(8.))
            .max(Pixels::ZERO);
        let window_fullscreen = window.is_fullscreen();
        let settings = self.settings.read(cx);
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let controls =
            matches!(window.window_decorations(), Decorations::Client { .. }) && !window_fullscreen;
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let controls = settings.window_controls() && !window_fullscreen;
        let decorated = cfg!(not(target_os = "macos")) && controls;
        let leading = decorated && settings.controls_on_left();
        #[cfg(not(target_os = "macos"))]
        let traffic_light = settings.traffic_light_controls();
        #[cfg(target_os = "macos")]
        let traffic_light = false;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let radius = crate::chrome::window_radius(settings, cx, window);
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let radius: Option<Pixels> = None;

        div()
            .flex()
            .items_center()
            .w_full()
            .h(height)
            .flex_none()
            .when_some(radius, |this, radius| this.rounded_t(radius))
            .when(!self.options.transparent && !theme.transparent, |this| {
                this.bg(theme.background)
            })
            // The height is a border box, so a bar that drops its border centres its controls
            // one pixel lower than one that keeps it. The edge is always an edge; only its
            // colour goes, and fullscreen's controls land where the workspace's do.
            .border_b_1()
            .border_color(match self.options.border {
                true => theme.title_bar_border,
                false => gpui::transparent_black(),
            })
            .window_control_area(gpui::WindowControlArea::Drag)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(
                    |this, event: &MouseDownEvent, window, _| match event.click_count {
                        1 => this.grabbed = true,
                        2 if !SYSTEM_ZOOMS => titlebar_double_click(window),
                        _ => {}
                    },
                ),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.grabbed = false),
            )
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, _| this.grabbed = false))
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, window, _| {
                if this.grabbed {
                    this.grabbed = false;
                    window.start_window_move();
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .when_else(
                        leading,
                        |this| this.pl_2(),
                        |this| this.pl(px(TITLE_BAR_LEFT_INSET)),
                    )
                    .pr_3()
                    .gap_3()
                    .when(navigation, |this| match offset > Pixels::ZERO {
                        true => this.w(offset),
                        false => this.min_w(LEFT_ZONE),
                    })
                    .when(leading, |this| {
                        this.child(window_controls(true, traffic_light))
                    })
                    .when(navigation, |this| {
                        this.child(self.toggle(cx)).child(self.logo(cx))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    // the search starts where the page's content does, as in YouTube Music
                    .when(navigation, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_none()
                                .min_w(search_lead)
                                .child(self.history(cx)),
                        )
                    })
                    .when(navigation, |this| this.children(self.search(cx)))
                    .child(div().flex_1())
                    .children(content)
                    .pr_3(),
            )
            .when(navigation, |this| {
                this.child(div().flex_none().pr_4().child(self.avatar(cx)))
            })
            .when_some(self.profile_menu.filter(|_| navigation), |this, at| {
                this.child(
                    ui::Popup::new(at, super::profiles::menu(cx)).on_close(cx.listener(
                        |this, _, _, cx| {
                            this.profile_menu = None;
                            cx.notify();
                        },
                    )),
                )
            })
            .when(decorated && !leading, |this| {
                this.child(
                    div()
                        .flex_none()
                        .when(cfg!(target_os = "windows") && !traffic_light, |this| {
                            this.h_full().self_stretch()
                        })
                        .when(!cfg!(target_os = "windows") || traffic_light, |this| {
                            this.pr_2()
                        })
                        .child(window_controls(false, traffic_light)),
                )
            })
    }
}

fn window_controls(leading: bool, traffic_light: bool) -> AnyElement {
    match traffic_light {
        true => TrafficLightControls::new(leading).into_any_element(),
        false => WindowControls::new(leading).into_any_element(),
    }
}

/// Runs the title bar's double-click action. macOS performs the action set in System Settings;
/// the window zooms everywhere else, since there is no such preference.
fn titlebar_double_click(window: &Window) {
    #[cfg(target_os = "macos")]
    window.titlebar_double_click();
    #[cfg(not(target_os = "macos"))]
    window.zoom_window();
}
