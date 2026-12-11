use gpui::{App, Context, Entity, Task};
use state::{AppSettings, Playback, Queue, Reloaded, Sonora};
use ui::{ActiveTheme as _, CoverPalette, Look, Theme, ThemeKind};

pub struct Adaptive {
    playback: Entity<Playback>,
    queue: Entity<Queue>,
    settings: Entity<AppSettings>,
    fullscreen: bool,
    cover: Option<String>,
    painted: CoverPalette,
    worn: Option<ThemeKind>,
    ahead: Option<Ahead>,
    task: Option<Task<()>>,
}

struct Ahead {
    cover: String,
    palette: Option<CoverPalette>,
    _task: Task<()>,
}

impl Adaptive {
    pub fn new(playback: Entity<Playback>, cx: &mut Context<Self>) -> Self {
        let sonora = Sonora::global(cx);
        let (queue, settings) = (sonora.queue.clone(), sonora.settings.clone());
        cx.observe(&playback, |this, _, cx| this.sync(false, cx))
            .detach();
        cx.observe(&settings, |this, _, cx| this.sync(false, cx))
            .detach();
        cx.subscribe(&settings, |this, _, _: &Reloaded, cx| {
            this.worn = None;
            this.sync(false, cx);
        })
        .detach();
        cx.observe(&queue, |this, _, cx| this.look_ahead(cx))
            .detach();

        let mut adaptive = Self {
            playback,
            queue,
            settings,
            fullscreen: false,
            cover: None,
            painted: CoverPalette::default(),
            worn: None,
            ahead: None,
            task: None,
        };
        adaptive.sync(false, cx);
        adaptive
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool, cx: &mut Context<Self>) {
        if self.fullscreen == fullscreen {
            return;
        }
        self.fullscreen = fullscreen;
        self.sync(true, cx);
    }

    fn sync(&mut self, instant: bool, cx: &mut Context<Self>) {
        let cover = self
            .settings
            .read(cx)
            .cover_tint(self.fullscreen)
            .then(|| {
                self.playback
                    .read(cx)
                    .track()
                    .and_then(|track| track.cover.clone())
            })
            .flatten();

        if cover == self.cover {
            self.apply(self.painted, instant, cx);
            return;
        }
        self.cover = cover.clone();

        let Some(cover) = cover else {
            self.task = None;
            self.apply(CoverPalette::default(), instant, cx);
            self.look_ahead(cx);
            return;
        };

        match self.ready(&cover) {
            Some(palette) => {
                self.task = None;
                self.apply(palette, instant, cx);
            }
            None => {
                let palette = ui::palette(cover, cx);
                self.task = Some(cx.spawn(async move |this, cx| {
                    let palette = palette.await;
                    this.update(cx, |this, cx| this.apply(palette, instant, cx))
                        .ok();
                }));
            }
        }
        self.look_ahead(cx);
    }

    fn kind(&self, cx: &App) -> ThemeKind {
        let settings = self.settings.read(cx);
        let kind = settings.look().kind;
        let darken = self.fullscreen && settings.ambient() && kind.resolved(cx) == ThemeKind::Light;

        match darken {
            true => ThemeKind::Dark,
            false => kind,
        }
    }

    fn apply(&mut self, palette: CoverPalette, instant: bool, cx: &mut App) {
        let kind = self.kind(cx);
        let theme = *cx.theme();
        if self.worn == Some(kind)
            && theme.tint == palette.primary
            && theme.tint_secondary == palette.secondary
        {
            return;
        }
        self.worn = Some(kind);
        self.painted = palette;

        let settings = Sonora::global(cx).settings.clone();
        let (look, overrides) = {
            let settings = settings.read(cx);
            (
                Look {
                    kind,
                    tint: palette.primary,
                    tint_secondary: palette.secondary,
                    ..settings.look()
                },
                settings.theme_overrides(),
            )
        };

        match instant {
            true => Theme::set(look, &overrides, cx),
            false => Theme::fade(look, &overrides, cx),
        }
    }

    fn ready(&mut self, cover: &str) -> Option<CoverPalette> {
        let palette = self
            .ahead
            .as_ref()
            .filter(|ahead| ahead.cover == cover)?
            .palette?;
        self.ahead = None;
        Some(palette)
    }

    fn look_ahead(&mut self, cx: &mut Context<Self>) {
        let next = match self.settings.read(cx).cover_tint(self.fullscreen) {
            true => {
                let queue = self.queue.read(cx);
                queue
                    .upcoming()
                    .next()
                    .or_else(|| queue.similar().next())
                    .and_then(|track| track.cover.clone())
            }
            false => None,
        };

        let Some(cover) = next else {
            self.ahead = None;
            return;
        };
        if self
            .ahead
            .as_ref()
            .is_some_and(|ahead| ahead.cover == cover)
        {
            return;
        }

        let palette = ui::palette(cover.clone(), cx);
        let wanted = cover.clone();
        let task = cx.spawn(async move |this, cx| {
            let palette = palette.await;
            this.update(cx, |this, _| {
                let Some(ahead) = this.ahead.as_mut().filter(|ahead| ahead.cover == wanted) else {
                    return;
                };
                ahead.palette = Some(palette);
            })
            .ok();
        });
        self.ahead = Some(Ahead {
            cover,
            palette: None,
            _task: task,
        });
    }
}
