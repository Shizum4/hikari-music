use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::shared::effects;
use crate::shared::local;
use crate::shared::popups::{SearchPopup, matches_query};
use crate::shared::text;
use crate::shared::veil::{Edge, veil};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, MouseUpEvent, Pixels, Render,
    SharedString, Task, Window, div, px, relative,
};
use gpui::{ScrollHandle, prelude::*, svg};
use i18n::{Language, t};
use music::WritingSystem;
use music::equalizer::{self, Preset};
use music::scrobble::{Link, Secret};
use router::{Destination, NavEntry, Screen, SettingsTab, navigate};
use state::{
    AppSettings, DiscordName, FullscreenControlsAutohide, Io, Playback, SYSTEM_FONT, Scan,
    ScrobbleState, Scrobbling, Session, SessionState, Sleep, Sonora, UpdateState, Updates,
};
use ui::{ActiveTheme as _, Deck, LEADING, Scrollbar, Scroller, eyebrow, snapped};
use ui::{
    Avatar, Button, Dismiss, Initials, Input, Look, MAX_FONT, MAX_LYRICS_SCALE, MIN_FONT,
    MIN_LYRICS_SCALE, MenuItem, Modal, Pace, Picker, Popovers, Rounding, Saver, Scrubber,
    ScrubberState, Separator, Skeleton, Stillness, Switch, TabBar, Text, Theme, Vacancy,
    VisualizerStyle,
};

/// How wide the settings column, the search field and the category bar grow at most.
const WIDTH: Pixels = px(640.);
/// How much a query found in a setting's title counts over one found in its detail.
const TITLE_WEIGHT: u32 = 2;
/// How far the rows are blurred where they pass under the header. One blur pass serves every
/// strip, so this is also the widest the haze gets. The renderer cuts a kernel off at 24 taps
/// on a quarter-resolution frame, so past about 32px a wider radius only flattens the curve.
const HEADER_BLUR: Pixels = px(1.);
/// How far past the header the rows keep dissolving, so the handoff under the blur has
/// no hard edge where sharp content emerges from the haze.
const HEADER_FADE_TAIL: Pixels = px(48.);
const LICENSE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

const PACKS: &str = "packs";
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "freebsd"))]
const WINDOW_ROUNDING: &str = "window-rounding";
const FULLSCREEN_CONTROLS_AUTOHIDE: &str = "fullscreen-controls-autohide";
const VISUALIZER_STYLE: &str = "visualizer-style";
const LANGUAGES: &str = "languages";
const TYPEFACES: &str = "typefaces";
const TYPEFACE_LIMIT: usize = 200;
const TYPEFACE_LEAD: usize = 2;
// faces previewed before a measurement
const TYPEFACE_GUESS: usize = 24;
// faces loaded per frame
const TYPEFACE_BATCH: usize = 3;
const STARTUP: &str = "startup";
const ENTRIES: &str = "entries";
const UNLIKE: &str = "unlike-action";
const ACCOUNT_MODE: &str = "account-mode";
const DISCORD_NAME: &str = "discord-name";
const DISCORD_BUTTONS: &str = "discord-buttons";
const MOTION: &str = "motion";
const PACE: &str = "pace";
const SAVER: &str = "saver";
const SLEEP: &str = "sleep";
const EQUALIZER_PRESETS: &str = "equalizer-presets";
// the step a dragged band snaps to, in decibels
const EQUALIZER_STEP: f32 = 0.5;
const SLEEP_MAX_MINUTES: u64 = 120;
const SLEEP_MAGNETS: [u64; 4] = [15, 30, 45, 60];
const SLEEP_MAGNET_WEIGHT: usize = 4;
const SLEEP_LAST: usize =
    SLEEP_MAX_MINUTES as usize + SLEEP_MAGNETS.len() * (SLEEP_MAGNET_WEIGHT - 1) + 1;

/// How tall one line of `step` text stands. The deck needs every row's height before it
/// builds anything, so wherever a height is summed from text, that text pins itself to this
/// leading and truncates to one line.
fn line(theme: &Theme, step: Text) -> Pixels {
    px((theme.text(step) / px(1.) * LEADING).round())
}

/// How tall a standard row draws: its padding over one title line and one detail line, the
/// layout `SettingsView::row` builds.
fn standard_height(theme: &Theme) -> Pixels {
    SECTION_GAP + line(theme, Text::Body) + ROW_GAP + line(theme, Text::Small) + SECTION_GAP
}

/// The deck draws only the rows in view, so every row's height is fixed by construction:
/// standard rows and titles keep one height each, separators are one pixel, and the three
/// composite rows sum theirs from fixed parts in `SettingsView::slot_height`.
const SEPARATOR_HEIGHT: Pixels = px(1.);
/// `gap_1`, the breathing room inside a summed row.
const ROW_GAP: Pixels = px(4.);
/// `gap_2`, the step between stacked buttons and band labels.
const BLOCK_GAP: Pixels = px(8.);
/// `gap_3` and `py_3`, the step between blocks of a composite row.
const SECTION_GAP: Pixels = px(12.);

/// One row of the settings page, described without building anything. The deck scores and
/// measures slots and only builds the ones in view, so typing a search or scrolling never
/// constructs the rows it does not show.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Title(&'static str),
    Sep,
    Startup,
    Entries,
    Language,
    Tray,
    TrayIcon,
    LocalFolder,
    UnlikeAction,
    DownloadLikes,
    Account,
    AccountMode,
    SpotifyAccount,
    MusicFolder,
    ImportFolder,
    ImportTakeout,
    PlayerGradient,
    Visualizer,
    VisualizerAbsolute,
    Icons,
    FullscreenControlsAutohide,
    OsFullscreen,
    PanelLyricsSize,
    FullscreenLyricsSize,
    BlurLyrics,
    Font,
    Typeface,
    Motion,
    Pace,
    Saver,
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    ServerSideDecorations,
    #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "macos")))]
    Decorations,
    #[cfg(not(target_os = "macos"))]
    Side,
    #[cfg(not(target_os = "macos"))]
    TrafficLights,
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "freebsd"))]
    WindowRounding,
    Normalisation,
    Gapless,
    Crossfade,
    SkipSilence,
    Sleep,
    StayAwake,
    SongAmbience,
    PlayVideos,
    Equalizer,
    EqualizerPreset,
    EqualizerBands,
    LyricsProviders,
    PreferLocalLyrics,
    Karaoke,
    Romanized,
    LyricsForLocal,
    ArtworkForLocal,
    Discord,
    DiscordName,
    DiscordShowPaused,
    DiscordBadge,
    DiscordAnonymous,
    DiscordButtons,
    Scrobble(usize),
    Version,
    Updates,
    AutoUpdates,
    UpdateNotes,
    RollbackUpdate,
    Log,
    License,
}

/// One setting on the page: the row that draws it, and the title and detail a search is
/// matched against.
struct Setting {
    title: SharedString,
    detail: SharedString,
    element: AnyElement,
}

/// One field of the scrobbling link dialog: which hint it carries, what it starts with, and
/// whether it holds a secret and so is drawn as dots.
struct Field {
    hint: &'static str,
    value: String,
    masked: bool,
}

pub struct SettingsView {
    session: Entity<Session>,
    playback: Entity<Playback>,
    settings: Entity<AppSettings>,
    updates: Entity<Updates>,
    tab: SettingsTab,
    search: Entity<Input>,
    /// The search field's text, trimmed. Empty means the page shows one category.
    query: String,
    /// How tall the header floating over the page measured last, so the rows start beneath it.
    header_height: Pixels,
    /// Whether the header has measured itself at least once. Until then the height is a
    /// zero stand-in, and the page stays hidden rather than flashing unpadded for a frame.
    header_measured: bool,
    /// How wide the rows measured last. The Widevine row wraps its explanation to this width
    /// and needs it before the deck is built, so the first frame falls back to the widest the
    /// column can be.
    column: Option<Pixels>,
    scrollbar: Entity<Scrollbar>,
    sleep: ScrubberState,
    /// One slider per equalizer band, lowest first.
    bands: Vec<ScrubberState>,
    pending_sleep: Option<Option<Sleep>>,
    popovers: Popovers,
    scrobbling: Entity<Scrobbling>,
    scrobble_first: Entity<Input>,
    scrobble_second: Entity<Input>,
    /// The service whose link dialog is open, by slug.
    scrobble_prompt: Option<&'static str>,
    /// The YouTube Music cookie paste, while its dialog is up.
    account_input: Entity<Input>,
    account_prompt: bool,
    account_task: Option<Task<()>>,
    account_error: Option<SharedString>,
    /// Holds the key focus while a dialog is up, so escape reaches the page and closes it,
    /// and is where the language and typeface pickers put it back when they close.
    focus: FocusHandle,
    /// Whether the focus has already been taken for the dialog that is up.
    grabbed: bool,
    languages: SearchPopup,
    typefaces: SearchPopup,
    typeface_faced: RefCell<HashSet<SharedString>>,
    installed: Option<Vec<SharedString>>,
    loading_fonts: bool,
    font_task: Option<Task<()>>,
}

impl SettingsView {
    pub fn new(
        session: Entity<Session>,
        playback: Entity<Playback>,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = Sonora::global(cx).settings.clone();
        let scrobbling = Sonora::global(cx).scrobbling.clone();
        cx.observe(&Sonora::global(cx).vault.clone(), |_, _, cx| cx.notify())
            .detach();
        let updates = Sonora::global(cx).updates.clone();
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        cx.observe(&scrobbling, |_, _, cx| cx.notify()).detach();
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        cx.observe(&playback, |_, _, cx| cx.notify()).detach();
        cx.observe(&Scan::global(cx), |_, _, cx| cx.notify())
            .detach();
        let me = cx.entity_id();
        let focus = cx.focus_handle();
        let languages = SearchPopup::new("settings-language-search", me, focus.clone(), cx);
        cx.observe(&languages.input(), |this, _, cx| {
            this.languages.changed(cx);
            cx.notify();
        })
        .detach();
        let typefaces = SearchPopup::new("settings-typeface-search", me, focus.clone(), cx);
        cx.observe(&typefaces.input(), |this, _, cx| {
            this.typefaces.changed(cx);
            cx.notify();
        })
        .detach();
        let search = cx.new(|cx| {
            Input::new("settings-search", cx)
                .icon("icons/search.svg")
                .clearable()
                // the field floats over the rows the page scrolls beneath it, so it frosts
                // them the way the category bar under it does
                .blurred()
        });
        cx.observe(&search, |this, input, cx| {
            let query = input.read(cx).text().trim().to_owned();
            // A search swaps the rows for hits from every category, so wherever the page was
            // scrolled to answers for nothing once one starts.
            if this.query.is_empty() && !query.is_empty() {
                this.scrollbar.update(cx, |bar, _| bar.place(Pixels::ZERO));
            }
            this.query = query;
            cx.notify();
        })
        .detach();

        Self {
            session,
            playback,
            settings,
            updates,
            tab: SettingsTab::General,
            search,
            query: String::new(),
            header_height: Pixels::ZERO,
            header_measured: false,
            column: None,
            scrollbar: cx.new(|_| Scrollbar::new(ScrollHandle::new()).watching(me)),
            sleep: ScrubberState::new("sleep"),
            bands: (0..equalizer::BANDS)
                .map(|band| ScrubberState::new(format!("equalizer-band-{band}")))
                .collect(),
            pending_sleep: None,
            popovers: Popovers::default(),
            focus,
            grabbed: false,
            scrobbling,
            scrobble_first: cx.new(|cx| Input::new("settings-scrobble-key", cx)),
            scrobble_second: cx.new(|cx| Input::new("settings-scrobble-secret", cx)),
            scrobble_prompt: None,
            account_input: cx.new(|cx| {
                let mut input = Input::new("settings-account-cookies", cx);
                input.set_hint("login-cookie-hint", cx);
                input.set_masked(true, cx);
                input
            }),
            account_prompt: false,
            account_task: None,
            account_error: None,
            languages,
            typefaces,
            typeface_faced: RefCell::new(HashSet::new()),
            installed: None,
            loading_fonts: false,
            font_task: None,
        }
    }

    /// Shows one category and ends any search, so a route always lands on a plain page.
    pub(crate) fn select(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.popovers.close();
        if !self.search.read(cx).text().is_empty() {
            self.search.update(cx, |input, cx| input.set_text("", cx));
        }
        cx.notify();
    }

    fn searching(&self) -> bool {
        !self.query.is_empty()
    }

    /// Takes the header's measured height. The header floats over the page, so the rows pad
    /// themselves by this much and scroll beneath it, and the scrollbar starts below it so
    /// the bar never slides under the blur.
    fn set_header_height(&mut self, height: Pixels, cx: &mut Context<Self>) {
        if self.header_height == height {
            return;
        }
        self.header_height = height;
        self.header_measured = true;
        self.scrollbar.update(cx, |bar, cx| {
            bar.set_track_top(height, cx);
        });
        cx.notify();
    }

    /// Takes the rows' measured width, which only the Widevine row's height depends on.
    fn set_column(&mut self, width: Pixels, cx: &mut Context<Self>) {
        if self.column == Some(width) {
            return;
        }
        self.column = Some(width);
        cx.notify();
    }

    /// The rows of the page as a deck: the current category's, or, while a search is on,
    /// every category's that answers it, best match first and without the group titles. Only
    /// the rows in view are ever built.
    fn panel(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let bare = match self.searching() {
            false => self.tab_slots(self.tab, cx),
            true => self.found(cx),
        };
        if bare.is_empty() {
            return Vacancy::new(t!("search-no-matches"))
                .icon("icons/search.svg")
                .py_6()
                .into_any_element();
        }

        let mut slots = Vec::with_capacity(bare.len() * 2);
        let mut parted = false;
        for slot in bare {
            let titled = matches!(slot, Slot::Title(_));
            if parted && !titled {
                slots.push(Slot::Sep);
            }
            parted = !titled;
            slots.push(slot);
        }

        let heights = slots
            .iter()
            .map(|slot| self.slot_height(*slot, window, cx))
            .collect::<Vec<_>>();
        Deck::new("settings-deck")
            .rows(heights)
            .draw(cx.processor(
                move |this: &mut Self, index: usize, _, cx| match slots.get(index) {
                    Some(slot) => this.slot_element(*slot, cx),
                    None => div().into_any_element(),
                },
            ))
            .into_any_element()
    }

    /// Every setting of every category that answers the query, best match first. Ties keep
    /// the order of the categories. Only titles and details are read; no row is built.
    fn found(&self, cx: &App) -> Vec<Slot> {
        let mut hits: Vec<(u32, Slot)> = SettingsTab::ALL
            .into_iter()
            .flat_map(|tab| self.tab_slots(tab, cx))
            .filter_map(|slot| {
                self.slot_score(slot, &self.query, cx)
                    .map(|score| (score, slot))
            })
            .collect();
        hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        hits.into_iter().map(|(_, slot)| slot).collect()
    }

    /// How well the slot answers `query`, or `None` when it does not. The query may span
    /// the title and the detail, and a hit in the title alone counts on top.
    fn slot_score(&self, slot: Slot, query: &str, cx: &App) -> Option<u32> {
        let (title, detail) = self.slot_meta(slot, cx)?;
        let both = format!("{} {}", title, detail);
        let whole = text::fuzzy(&both, query)?;
        let titled = text::fuzzy(&title, query).unwrap_or(0) * TITLE_WEIGHT;
        Some(whole + titled)
    }

    fn tab_slots(&self, tab: SettingsTab, cx: &App) -> Vec<Slot> {
        match tab {
            SettingsTab::General => vec![
                Slot::Startup,
                Slot::Entries,
                Slot::Language,
                Slot::Title("settings-group-window"),
                Slot::Tray,
                Slot::TrayIcon,
                Slot::Title("settings-group-account"),
                Slot::Account,
                Slot::AccountMode,
                Slot::SpotifyAccount,
                Slot::Title("settings-group-downloads"),
                Slot::DownloadLikes,
                Slot::UnlikeAction,
                Slot::MusicFolder,
                Slot::ImportFolder,
                Slot::ImportTakeout,
                Slot::Title("settings-group-library"),
                Slot::LocalFolder,
            ],
            SettingsTab::Appearance => vec![
                Slot::Title("settings-tab-general"),
                Slot::Icons,
                Slot::Title("settings-group-fullscreen"),
                Slot::PlayerGradient,
            ]
            .into_iter()
            .chain([Slot::Visualizer])
            .chain(
                self.settings
                    .read(cx)
                    .visualizer_style()
                    .shown()
                    .then_some(Slot::VisualizerAbsolute),
            )
            .chain([
                Slot::FullscreenControlsAutohide,
                Slot::OsFullscreen,
                Slot::Title("settings-group-lyrics"),
                Slot::PanelLyricsSize,
                Slot::FullscreenLyricsSize,
                Slot::BlurLyrics,
                Slot::Title("settings-group-text"),
                Slot::Font,
                Slot::Typeface,
                Slot::Title("settings-group-motion"),
                Slot::Motion,
                Slot::Pace,
                Slot::Saver,
            ])
            .chain(self.decoration_slots(cx))
            .collect(),
            SettingsTab::Playback => {
                let mut slots = vec![
                    Slot::Title("settings-tab-general"),
                    Slot::Normalisation,
                    Slot::Gapless,
                    Slot::Crossfade,
                    Slot::SkipSilence,
                    Slot::Sleep,
                    Slot::StayAwake,
                    Slot::SongAmbience,
                    Slot::PlayVideos,
                ];
                slots.extend([Slot::Title("settings-group-equalizer"), Slot::Equalizer]);
                if self.playback.read(cx).equalizer() {
                    slots.push(Slot::EqualizerPreset);
                    slots.push(Slot::EqualizerBands);
                }
                slots.extend([Slot::Title("settings-group-lyrics"), Slot::LyricsProviders]);
                if self
                    .settings
                    .read(cx)
                    .lyrics_provider_enabled(music::lyrics::LOCAL)
                {
                    slots.push(Slot::PreferLocalLyrics);
                }
                slots.extend([Slot::Karaoke, Slot::Romanized]);
                slots
            }
            SettingsTab::Privacy => {
                vec![
                    Slot::Title("settings-group-lyrics"),
                    Slot::LyricsForLocal,
                    Slot::Title("settings-group-discord"),
                    Slot::ArtworkForLocal,
                ]
            }
            SettingsTab::Integrations => self
                .discord_slots(cx)
                .into_iter()
                .chain([Slot::Title("settings-group-scrobbling")])
                .chain(self.scrobble_slots(cx))
                .collect(),
            SettingsTab::Updates => {
                let updates = self.updates.read(cx);
                let mut slots = vec![Slot::Version, Slot::Updates];
                if updates.installed() {
                    if matches!(updates.state(), UpdateState::Offered(_)) {
                        slots.push(Slot::UpdateNotes);
                    }
                    slots.push(Slot::AutoUpdates);
                    if updates.can_rollback() {
                        slots.push(Slot::RollbackUpdate);
                    }
                }
                slots.extend([Slot::Log, Slot::License]);
                slots
            }
        }
    }

    /// The title and detail a search is matched against, without building the row. Kept next
    /// to the builders by key: a new row needs its pair here to be found.
    #[allow(
        clippy::too_many_lines,
        reason = "one arm per row keeps the keys beside the rows"
    )]
    fn slot_meta(&self, slot: Slot, cx: &App) -> Option<(SharedString, SharedString)> {
        let meta = match slot {
            Slot::Title(_) | Slot::Sep => return None,
            Slot::Startup => (t!("settings-startup"), t!("settings-startup-detail")),
            Slot::Entries => (t!("settings-entries"), t!("settings-entries-detail")),
            Slot::Language => (t!("settings-language"), t!("settings-language-detail")),
            Slot::Tray => (
                t!("settings-close-to-tray"),
                t!("settings-close-to-tray-detail"),
            ),
            Slot::TrayIcon => (t!("settings-tray-icon"), t!("settings-tray-icon-detail")),
            Slot::UnlikeAction => (t!("settings-unlike"), t!("settings-unlike-detail")),
            Slot::DownloadLikes => (
                t!("settings-download-likes"),
                t!("settings-download-likes-detail"),
            ),
            Slot::Account => (t!("settings-account"), t!("settings-account-detail")),
            Slot::AccountMode => (
                t!("settings-account-mode"),
                t!("settings-account-mode-detail"),
            ),
            Slot::SpotifyAccount => (
                t!("settings-spotify-account"),
                t!("settings-spotify-account-detail"),
            ),
            Slot::MusicFolder => (
                t!("settings-music-folder"),
                Sonora::global(cx)
                    .vault
                    .read(cx)
                    .music_root()
                    .display()
                    .to_string()
                    .into(),
            ),
            Slot::ImportFolder => (t!("settings-import"), t!("settings-import-detail")),
            Slot::ImportTakeout => (t!("settings-takeout"), t!("settings-takeout-detail")),
            Slot::LocalFolder => (
                t!("settings-local-folder"),
                match self.session.read(cx).local_paths().is_empty() {
                    true => t!("settings-local-folder-empty"),
                    false => SharedString::default(),
                },
            ),
            Slot::PlayerGradient => (t!("settings-ambient"), t!("settings-ambient-detail")),
            Slot::Visualizer => (t!("settings-visualizer"), t!("settings-visualizer-detail")),
            Slot::VisualizerAbsolute => (
                t!("settings-visualizer-absolute"),
                t!("settings-visualizer-absolute-detail"),
            ),
            Slot::Icons => (t!("settings-icons"), t!("settings-icons-detail")),
            Slot::FullscreenControlsAutohide => (
                t!("settings-fullscreen-controls-autohide"),
                t!("settings-fullscreen-controls-autohide-detail"),
            ),
            Slot::OsFullscreen => (
                t!("settings-os-fullscreen"),
                t!("settings-os-fullscreen-detail"),
            ),
            Slot::PanelLyricsSize => (
                i18n::lookup("settings-panel-lyrics-size", None),
                i18n::lookup("settings-panel-lyrics-size-detail", None),
            ),
            Slot::FullscreenLyricsSize => (
                i18n::lookup("settings-fullscreen-lyrics-size", None),
                i18n::lookup("settings-fullscreen-lyrics-size-detail", None),
            ),
            Slot::BlurLyrics => (
                t!("settings-blur-lyrics"),
                t!("settings-blur-lyrics-detail"),
            ),
            Slot::Font => (t!("settings-font"), t!("settings-font-detail")),
            Slot::Typeface => (t!("settings-typeface"), t!("settings-typeface-detail")),
            Slot::Motion => (t!("settings-motion"), t!("settings-motion-detail")),
            Slot::Pace => (t!("settings-pace"), t!("settings-pace-detail")),
            Slot::Saver => (t!("settings-saver"), t!("settings-saver-detail")),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            Slot::ServerSideDecorations => (
                t!("settings-server-side-decorations"),
                t!("settings-server-side-decorations-detail"),
            ),
            #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "macos")))]
            Slot::Decorations => (
                t!("settings-window-controls"),
                t!("settings-window-controls-detail"),
            ),
            #[cfg(not(target_os = "macos"))]
            Slot::Side => (
                t!("settings-controls-side"),
                t!("settings-controls-side-detail"),
            ),
            #[cfg(not(target_os = "macos"))]
            Slot::TrafficLights => (
                t!("settings-traffic-light-controls"),
                t!("settings-traffic-light-controls-detail"),
            ),
            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "freebsd"))]
            Slot::WindowRounding => (
                t!("settings-window-rounding"),
                t!("settings-window-rounding-detail"),
            ),
            Slot::Normalisation => (
                t!("settings-normalisation"),
                t!("settings-normalisation-detail"),
            ),
            Slot::Gapless => (t!("settings-gapless"), t!("settings-gapless-detail")),
            Slot::Crossfade => (t!("settings-crossfade"), t!("settings-crossfade-detail")),
            Slot::SkipSilence => (
                t!("settings-skip-silence"),
                t!("settings-skip-silence-detail"),
            ),
            Slot::Sleep => (t!("settings-sleep"), t!("settings-sleep-detail")),
            Slot::PlayVideos => (
                t!("settings-play-videos"),
                t!("settings-play-videos-detail"),
            ),
            Slot::SongAmbience => (
                t!("settings-song-ambience"),
                t!("settings-song-ambience-detail"),
            ),
            Slot::StayAwake => (t!("settings-stay-awake"), t!("settings-stay-awake-detail")),
            Slot::Equalizer => (t!("settings-equalizer"), t!("settings-equalizer-detail")),
            Slot::EqualizerPreset => (
                t!("settings-equalizer-preset"),
                t!("settings-equalizer-preset-detail"),
            ),
            Slot::EqualizerBands => (t!("settings-group-equalizer"), SharedString::default()),
            Slot::LyricsProviders => (
                t!("settings-lyrics-providers"),
                t!("settings-lyrics-providers-detail"),
            ),
            Slot::PreferLocalLyrics => (
                t!("settings-prefer-local-lyrics"),
                t!("settings-prefer-local-lyrics-detail"),
            ),
            Slot::Karaoke => (
                t!("settings-karaoke-lyrics"),
                t!("settings-karaoke-lyrics-detail"),
            ),
            Slot::Romanized => (
                t!("settings-romanized-lyrics"),
                t!("settings-romanized-lyrics-detail"),
            ),
            Slot::LyricsForLocal => (
                t!("settings-lyrics-for-local-files"),
                t!("settings-lyrics-for-local-files-detail"),
            ),
            Slot::Discord => (t!("settings-discord"), t!("settings-discord-detail")),
            Slot::DiscordName => (
                t!("settings-discord-name"),
                t!("settings-discord-name-detail"),
            ),
            Slot::DiscordShowPaused => (
                t!("settings-discord-show-paused"),
                t!("settings-discord-show-paused-detail"),
            ),
            Slot::DiscordBadge => (
                t!("settings-discord-badge"),
                t!("settings-discord-badge-detail"),
            ),
            Slot::ArtworkForLocal => (
                t!("settings-artwork-for-local-files"),
                t!("settings-artwork-for-local-files-detail"),
            ),
            Slot::DiscordAnonymous => (
                t!("settings-discord-anonymous"),
                t!("settings-discord-anonymous-detail"),
            ),
            Slot::DiscordButtons => (
                t!("settings-discord-buttons"),
                t!("settings-discord-buttons-detail"),
            ),
            Slot::Scrobble(index) => {
                let rows = self.scrobbling.read(cx).rows();
                let row = rows.get(index)?;
                let service = row.id();
                let detail = match row.state() {
                    ScrobbleState::Off => t!("settings-scrobble-off"),
                    ScrobbleState::Linking => t!("settings-scrobble-waiting"),
                    ScrobbleState::On(name) => match name.is_empty() {
                        true => t!("settings-scrobble-on"),
                        false => t!("settings-scrobble-as", name = name.as_ref()),
                    },
                    ScrobbleState::Failed(key) => i18n::lookup(key, None),
                };
                (i18n::lookup(&format!("settings-{service}"), None), detail)
            }
            Slot::Version => (t!("settings-version"), t!("settings-version-detail")),
            Slot::Updates => (t!("settings-tab-updates"), t!("settings-check-updates")),
            Slot::AutoUpdates => (
                t!("settings-auto-updates"),
                t!("settings-auto-updates-detail"),
            ),
            Slot::UpdateNotes => (t!("update-notes"), t!("update-notes-detail")),
            Slot::RollbackUpdate => (t!("update-rollback"), t!("update-rollback-detail")),
            Slot::Log => (t!("settings-log"), t!("settings-log-detail")),
            Slot::License => (t!("settings-license"), t!("settings-license-detail")),
        };
        Some(meta)
    }

    /// How tall the slot draws. Standard rows share one height with the row builder, and
    /// the composite rows sum theirs from the same fixed parts their elements are built of.
    fn slot_height(&self, slot: Slot, window: &Window, cx: &App) -> Pixels {
        let theme = *cx.theme();
        match slot {
            Slot::Title(_) => snapped(theme.metrics.row, window),
            Slot::Sep => SEPARATOR_HEIGHT,
            Slot::LocalFolder => snapped(self.local_height(&theme, cx), window),
            Slot::EqualizerBands => snapped(
                SECTION_GAP
                    + line(&theme, Text::Tiny)
                    + BLOCK_GAP
                    + theme.metrics.cover
                    + BLOCK_GAP
                    + line(&theme, Text::Tiny)
                    + SECTION_GAP,
                window,
            ),
            _ => snapped(standard_height(&theme), window),
        }
    }

    /// The local folder block: the header over one line per watched folder.
    fn local_height(&self, theme: &Theme, cx: &App) -> Pixels {
        let mut total = standard_height(theme);
        let paths = self.session.read(cx).local_paths().len();
        if paths > 0 {
            total += ROW_GAP
                + theme.metrics.control_small * paths as f32
                + ROW_GAP * paths.saturating_sub(1) as f32
                + BLOCK_GAP;
        }
        total
    }

    /// Builds the slot's row. Asked only for the rows in view, every frame they are.
    fn slot_element(&self, slot: Slot, cx: &mut Context<Self>) -> AnyElement {
        match slot {
            Slot::Title(key) => div()
                .h(cx.theme().metrics.row)
                .flex()
                .flex_col()
                .justify_end()
                .pb_1()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(eyebrow(i18n::lookup(key, None), cx)),
                )
                .into_any_element(),
            Slot::Sep => Separator::horizontal().w_full().into_any_element(),
            Slot::Startup => self.startup_row(cx).element,
            Slot::Entries => self.entries_row(cx).element,
            Slot::Language => self.language_row(cx).element,
            Slot::Tray => self.tray_row(cx).element,
            Slot::TrayIcon => self.tray_icon_row(cx).element,
            Slot::LocalFolder => self.local_folder_row(cx).element,
            Slot::UnlikeAction => self.unlike_row(cx).element,
            Slot::DownloadLikes => self.download_likes_row(cx).element,
            Slot::Account => self.account_row(cx).element,
            Slot::AccountMode => self.account_mode_row(cx).element,
            Slot::SpotifyAccount => self.spotify_account_row(cx).element,
            Slot::MusicFolder => self.music_folder_row(cx).element,
            Slot::ImportFolder => self.import_row(cx).element,
            Slot::ImportTakeout => self.takeout_row(cx).element,
            Slot::PlayerGradient => self.player_gradient_row(cx).element,
            Slot::Visualizer => self.visualizer_style_row(cx).element,
            Slot::VisualizerAbsolute => self.visualizer_absolute_row(cx).element,
            Slot::Icons => self.icons_row(cx).element,
            Slot::FullscreenControlsAutohide => self.fullscreen_controls_autohide_row(cx).element,
            Slot::OsFullscreen => self.os_fullscreen_row(cx).element,
            Slot::PanelLyricsSize => self.panel_lyrics_size_row(cx).element,
            Slot::FullscreenLyricsSize => self.fullscreen_lyrics_size_row(cx).element,
            Slot::BlurLyrics => self.blur_lyrics_row(cx).element,
            Slot::Font => self.font_row(cx).element,
            Slot::Typeface => self.typeface_row(cx).element,
            Slot::Motion => self.motion_row(cx).element,
            Slot::Pace => self.pace_row(cx).element,
            Slot::Saver => self.saver_row(cx).element,
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            Slot::ServerSideDecorations => self.server_side_decorations_row(cx).element,
            #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "macos")))]
            Slot::Decorations => self.decorations_row(cx).element,
            #[cfg(not(target_os = "macos"))]
            Slot::Side => self.side_row(cx).element,
            #[cfg(not(target_os = "macos"))]
            Slot::TrafficLights => self.traffic_light_controls_row(cx).element,
            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "freebsd"))]
            Slot::WindowRounding => self.window_rounding_row(cx).element,
            Slot::Normalisation => self.playback_row(cx).element,
            Slot::Gapless => self.gapless_row(cx).element,
            Slot::Crossfade => self.crossfade_row(cx).element,
            Slot::SkipSilence => self.skip_silence_row(cx).element,
            Slot::Sleep => self.sleep_row(cx).element,
            Slot::PlayVideos => self.play_videos_row(cx).element,
            Slot::SongAmbience => self.song_ambience_row(cx).element,
            Slot::StayAwake => self.stay_awake_row(cx).element,
            Slot::Equalizer => self.equalizer_row(cx).element,
            Slot::EqualizerPreset => self.equalizer_preset_row(cx).element,
            Slot::EqualizerBands => self.equalizer_bands_row(cx).element,
            Slot::LyricsProviders => self.lyrics_providers_row(cx).element,
            Slot::PreferLocalLyrics => self.prefer_local_lyrics_row(cx).element,
            Slot::Karaoke => self.karaoke_lyrics_row(cx).element,
            Slot::Romanized => self.romanized_lyrics_row(cx).element,
            Slot::LyricsForLocal => self.lyrics_for_local_files_row(cx).element,
            Slot::Discord => self.discord_row(cx).element,
            Slot::DiscordName => self.discord_name_row(cx).element,
            Slot::DiscordShowPaused => self.discord_show_paused_row(cx).element,
            Slot::DiscordBadge => self.discord_badge_row(cx).element,
            Slot::ArtworkForLocal => self.artwork_for_local_files_row(cx).element,
            Slot::DiscordAnonymous => self.discord_anonymous_row(cx).element,
            Slot::DiscordButtons => self.discord_buttons_row(cx).element,
            Slot::Scrobble(index) => match index < self.scrobbling.read(cx).rows().len() {
                true => self.scrobble_row(index, cx).element,
                false => div().into_any_element(),
            },
            Slot::Version => self.version_row(cx).element,
            Slot::Updates => self.updates_row(cx).element,
            Slot::AutoUpdates => self.auto_updates_row(cx).element,
            Slot::UpdateNotes => self.update_notes_row(cx).element,
            Slot::RollbackUpdate => self.rollback_update_row(cx).element,
            Slot::Log => self.log_row(cx).element,
            Slot::License => self.license_row(cx).element,
        }
    }

    fn look(&self, cx: &Context<Self>) -> Look {
        Look {
            tint: cx.theme().tint,
            tint_secondary: cx.theme().tint_secondary,
            ..self.settings.read(cx).look()
        }
    }

    #[allow(
        unused_variables,
        reason = "cx is unused on macOS, no slots are listed there"
    )]
    fn decoration_slots(&self, cx: &App) -> Vec<Slot> {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let mut slots = vec![
            Slot::Title("settings-group-window-style"),
            Slot::ServerSideDecorations,
            Slot::Side,
            Slot::TrafficLights,
        ];
        // Server-side decorations put the compositor in charge of the frame, so window
        // rounding is only ever this app's call with client-side ones.
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if !self.settings.read(cx).server_side_decorations() {
            slots.push(Slot::WindowRounding);
        }
        #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "macos")))]
        let slots = vec![
            Slot::Title("settings-group-title-bar"),
            Slot::Decorations,
            Slot::Side,
            Slot::TrafficLights,
            Slot::WindowRounding,
        ];
        #[cfg(target_os = "macos")]
        let slots = Vec::<Slot>::new();
        slots
    }

    fn startup_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let chosen = Screen::from_id(self.settings.read(cx).startup()).unwrap_or(Screen::Home);
        let current = i18n::lookup(chosen.key(), None);
        let guest = !self.session.read(cx).authenticated();

        let picker = Picker::new(STARTUP, &self.popovers, current)
            .width(Picker::NARROW)
            .items(Screen::ALL.map(|screen| {
                let item = MenuItem::new(screen.id(), i18n::lookup(screen.key(), None))
                    .selected(screen == chosen);
                match guest && screen.needs_account() {
                    true => item.disabled().tooltip("settings-startup-no-guest"),
                    false => item.on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |settings, cx| settings.set_startup(screen.id(), cx));
                        cx.notify();
                    })),
                }
            }));

        self.row(
            t!("settings-startup"),
            t!("settings-startup-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    /// Settings > Downloads > When unliked or removed: Delete (default) or Keep, per profile.
    fn unlike_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let vault = Sonora::global(cx).vault.clone();
        let keep = vault.update(cx, |vault, cx| vault.keeps_on_unlike(cx));
        let label = |keep: bool| match keep {
            true => t!("settings-unlike-keep"),
            false => t!("settings-unlike-delete"),
        };
        let picker = Picker::new(UNLIKE, &self.popovers, label(keep))
            .width(Picker::NARROW)
            .items([false, true].map(|choice| {
                let vault = vault.clone();
                MenuItem::new(
                    match choice {
                        true => "unlike-keep",
                        false => "unlike-delete",
                    },
                    label(choice),
                )
                .selected(choice == keep)
                .on_click(cx.listener(move |_, _, _, cx| {
                    vault.update(cx, |vault, cx| vault.set_keeps_on_unlike(choice, cx));
                    cx.notify();
                }))
            }));
        self.row(
            t!("settings-unlike"),
            t!("settings-unlike-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    /// Settings > Downloads > Import folder: pick a folder, confirm, then move its audio files
    /// into the music folder (verified before anything is deleted).
    /// Settings > Downloads > Music folder: where downloads live, with a way to move them.
    fn music_folder_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let vault = Sonora::global(cx).vault.read(cx);
        let busy = vault.importing();
        let root = vault.music_root().to_owned();
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(
                Button::new("open-music-folder")
                    .label(t!("settings-music-folder-open"))
                    .small()
                    .outline()
                    .on_click(move |_, _, _| {
                        if let Err(error) = open_path(&root) {
                            log::warn!("settings: cannot open {}: {error}", root.display());
                        }
                    }),
            )
            .child(
                Button::new("change-music-folder")
                    .label(match busy {
                        true => t!("settings-music-folder-moving"),
                        false => t!("settings-music-folder-change"),
                    })
                    .icon("icons/folder-plus.svg")
                    .small()
                    .outline()
                    .disabled(busy)
                    .on_click(|_, _, cx| change_music_folder(cx)),
            );
        self.row(
            t!("settings-music-folder"),
            vault.music_root().display().to_string().into(),
            theme.muted_foreground,
            theme.text(Text::Small),
            buttons.into_any_element(),
        )
    }

    fn import_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let importing = Sonora::global(cx).vault.read(cx).importing();
        let button = Button::new("import-folder")
            .label(match importing {
                true => t!("settings-importing"),
                false => t!("settings-import-pick"),
            })
            .icon("icons/folder-plus.svg")
            .small()
            .outline()
            .disabled(importing)
            .on_click(|_, _, cx| import_folder(cx));
        self.row(
            t!("settings-import"),
            t!("settings-import-detail"),
            muted,
            small,
            button.into_any_element(),
        )
    }

    /// Settings > Downloads > YouTube Music Takeout: likes, playlists and plays from a Google
    /// Takeout folder. Liked and listed songs are downloaded like any other like.
    fn takeout_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let importing = Sonora::global(cx).vault.read(cx).importing();
        let button = Button::new("import-takeout")
            .label(match importing {
                true => t!("settings-importing"),
                false => t!("settings-import-pick"),
            })
            .icon("icons/folder-plus.svg")
            .small()
            .outline()
            .disabled(importing)
            .on_click(|_, _, cx| import_takeout(cx));
        self.row(
            t!("settings-takeout"),
            t!("settings-takeout-detail"),
            muted,
            small,
            button.into_any_element(),
        )
    }

    fn entries_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);

        let picker = Picker::new(ENTRIES, &self.popovers, t!("settings-entries-pick"))
            .width(Picker::REGULAR)
            .sticky()
            .items(NavEntry::ALL.map(|entry| {
                let shown = self.settings.read(cx).nav_shown(entry.id());

                MenuItem::new(entry.id(), i18n::lookup(entry.key(), None))
                    .selected(shown)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.update(cx, |settings, cx| {
                            settings.set_nav_shown(entry.id(), !shown, cx)
                        });
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-entries"),
            t!("settings-entries-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn language_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let chosen = self.settings.read(cx).language().to_owned();
        let current = match Language::from_id(&chosen) {
            Some(language) => SharedString::from(language.label()),
            None => t!("settings-language-system"),
        };

        let asked = self.languages.query();
        let entries = std::iter::once((i18n::AUTO, t!("settings-language-system")))
            .chain(
                Language::ALL
                    .into_iter()
                    .map(|language| (language.id(), SharedString::from(language.label()))),
            )
            .filter(|(id, label)| matches_query(id, label, &asked))
            .collect::<Vec<_>>();
        let barren = entries.is_empty();
        let count = entries.len();
        let cursor = self.languages.cursor(count);
        let submitted = entries.clone();

        let picker = Picker::new(LANGUAGES, &self.popovers, current)
            .width(Picker::WIDE)
            .menu(self.languages.menu("languages-menu", Picker::WIDE))
            .items(entries.into_iter().enumerate().map(|(place, (id, label))| {
                MenuItem::new(id, label)
                    .selected(place == cursor)
                    .checked(chosen == id)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |settings, cx| settings.set_language(id, cx));
                        this.popovers.close();
                        cx.notify();
                    }))
            }))
            .when(barren, |picker| {
                picker
                    .item(MenuItem::new("language-empty", t!("settings-language-none")).disabled())
            });
        let picker = self.languages.controls(
            picker,
            count,
            move |this, place, _, cx| {
                let Some((id, _)) = submitted.get(place) else {
                    return;
                };
                this.settings
                    .update(cx, |settings, cx| settings.set_language(*id, cx));
                this.popovers.close();
                cx.notify();
            },
            cx,
        );

        self.row(
            t!("settings-language"),
            t!("settings-language-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn typeface_entries(&self) -> Vec<SharedString> {
        let asked = self.typefaces.query();
        let installed = self.installed.as_deref().unwrap_or_default();

        std::iter::once(SharedString::from(SYSTEM_FONT))
            .chain(installed.iter().cloned())
            .filter(|name| {
                let label = match name.as_ref() == SYSTEM_FONT {
                    true => t!("settings-typeface-system"),
                    false => name.clone(),
                };
                matches_query(name, &label, &asked)
            })
            .take(TYPEFACE_LIMIT)
            .collect()
    }

    fn typeface_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let chosen = self.settings.read(cx).font().to_owned();
        let bundled = chosen == SYSTEM_FONT;
        let current = match bundled {
            true => t!("settings-typeface-system"),
            false => SharedString::from(chosen.clone()),
        };

        let picking = self.popovers.shows(TYPEFACES);
        let asked = self.typefaces.query();
        let installed = self.installed.as_deref().unwrap_or_default();

        let mut entries = Vec::new();
        if picking {
            entries.push((
                SharedString::from(SYSTEM_FONT),
                t!("settings-typeface-system"),
            ));
            entries.extend(installed.iter().map(|name| (name.clone(), name.clone())));
            entries = entries
                .into_iter()
                .filter(|(id, label)| matches_query(id, label, &asked))
                .take(TYPEFACE_LIMIT)
                .collect();
        }

        let barren = picking && entries.is_empty();
        let count = entries.len();
        let cursor = self.typefaces.cursor(count);
        let submitted = entries
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();

        let mut items = Vec::new();
        let mut waiting = false;

        if picking {
            let scroll = self.typefaces.scroll(cx);
            let row = scroll
                .bounds_for_item(0)
                .map(|item| item.size.height)
                .filter(|height| *height > px(0.));
            let first = row.map_or(cursor, |row| {
                ((-scroll.offset().y) / row).floor().max(0.) as usize
            });
            let shown = row.map_or(TYPEFACE_GUESS, |row| {
                (self.typefaces.height() / row).ceil() as usize
            });
            let previewed = first.saturating_sub(TYPEFACE_LEAD)..first + shown + TYPEFACE_LEAD;

            let mut budget = TYPEFACE_BATCH;
            let mut faced = self.typeface_faced.borrow_mut();

            // forget the faces that scrolled out of view, so scrolling back spends
            // the per-frame budget on them again rather than facing them all at once
            faced.retain(|name| {
                entries
                    .iter()
                    .enumerate()
                    .any(|(place, (id, _))| id == name && previewed.contains(&place))
            });

            items = entries
                .into_iter()
                .enumerate()
                .map(|(place, (id, label))| {
                    let name = id.clone();
                    let preview = name.clone();
                    let wanted = name.as_ref() != SYSTEM_FONT && previewed.contains(&place);
                    let shows = match (wanted, faced.contains(&name)) {
                        (false, _) => false,
                        (true, true) => true,
                        (true, false) => match budget {
                            0 => {
                                waiting = true;
                                false
                            }
                            _ => {
                                budget -= 1;
                                faced.insert(name.clone());
                                true
                            }
                        },
                    };
                    MenuItem::new(id, label)
                        .selected(place == cursor)
                        .checked(chosen == name.as_ref())
                        .when(shows, |item| item.face(preview))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let name = name.to_string();
                            this.settings
                                .update(cx, |settings, cx| settings.set_font(name, cx));
                            this.popovers.close();
                            cx.notify();
                        }))
                })
                .collect::<Vec<_>>();
            drop(faced);
        }

        if waiting {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }

        let picker = Picker::new(TYPEFACES, &self.popovers, current)
            .width(Picker::WIDE)
            .menu(self.typefaces.menu("typefaces-menu", Picker::WIDE))
            .items(items)
            .when(self.loading_fonts, |picker| {
                picker.item(
                    MenuItem::new("typeface-loading", t!("settings-typeface-loading")).disabled(),
                )
            })
            .when(barren && !self.loading_fonts, |picker| {
                picker
                    .item(MenuItem::new("typeface-empty", t!("settings-typeface-none")).disabled())
            });

        let keys = self.typefaces.controls(
            picker,
            count,
            move |this, place, _, cx| {
                let Some(name) = submitted.get(place) else {
                    return;
                };
                this.settings
                    .update(cx, |settings, cx| settings.set_font(name.to_string(), cx));
                this.popovers.close();
                cx.notify();
            },
            cx,
        );

        self.row(
            t!("settings-typeface"),
            t!("settings-typeface-detail"),
            muted,
            small,
            keys.into_any_element(),
        )
    }

    fn font_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let look = self.look(cx);
        let overrides = self.settings.read(cx).theme_overrides();

        let step = move |id: &'static str, label: &'static str, delta: f32| {
            let overrides = overrides.clone();
            let wanted = (look.font + delta).clamp(MIN_FONT, MAX_FONT);

            Button::new(id)
                .label(label)
                .small()
                .outline()
                .disabled(wanted == look.font)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_font_size(wanted, cx));
                    Theme::set(
                        Look {
                            font: wanted,
                            ..look
                        },
                        &overrides,
                        cx,
                    );
                    cx.notify();
                }))
        };

        let actions = div()
            .flex()
            .items_center()
            .gap_2()
            .child(step("font-smaller", "−", -1.))
            .child(div().child(t!("settings-font-value", size = look.font.round() as i64)))
            .child(step("font-larger", "+", 1.));

        self.row(
            t!("settings-font"),
            t!("settings-font-detail"),
            muted,
            small,
            actions.into_any_element(),
        )
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn server_side_decorations_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let enabled = self.settings.read(cx).server_side_decorations();

        self.row(
            t!("settings-server-side-decorations"),
            t!("settings-server-side-decorations-detail"),
            muted,
            small,
            Switch::new("server-side-decorations", enabled)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let decorations = this.settings.update(cx, |settings, cx| {
                        settings.set_server_side_decorations(!enabled, cx);
                        settings.window_decorations()
                    });
                    window.request_decorations(decorations);
                }))
                .into_any_element(),
        )
    }

    #[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "macos")))]
    fn decorations_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).window_controls();

        self.row(
            t!("settings-window-controls"),
            t!("settings-window-controls-detail"),
            muted,
            small,
            Switch::new("window-controls", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_window_controls(!on, cx));
                }))
                .into_any_element(),
        )
    }

    #[cfg(not(target_os = "macos"))]
    fn traffic_light_controls_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).traffic_light_controls();

        self.row(
            t!("settings-traffic-light-controls"),
            t!("settings-traffic-light-controls-detail"),
            muted,
            small,
            Switch::new("traffic-light-controls", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_traffic_light_controls(!on, cx)
                    });
                }))
                .into_any_element(),
        )
    }

    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "freebsd"))]
    fn window_rounding_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let current = self.settings.read(cx).window_rounding();

        let picker = Picker::new(WINDOW_ROUNDING, &self.popovers, current.label())
            .width(Picker::NARROW)
            .items(Rounding::ALL.into_iter().map(|rounding| {
                MenuItem::new(rounding.id(), rounding.label())
                    .selected(current == rounding)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.update(cx, |settings, cx| {
                            settings.set_window_rounding(rounding, cx)
                        });
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-window-rounding"),
            t!("settings-window-rounding-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    #[cfg(not(target_os = "macos"))]
    fn side_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let settings = self.settings.read(cx);
        let left = settings.controls_on_left();
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let shown = !settings.server_side_decorations();
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let shown = settings.window_controls();

        self.row(
            t!("settings-controls-side"),
            t!("settings-controls-side-detail"),
            muted,
            small,
            Button::new("controls-side")
                .label(match left {
                    true => t!("common-left"),
                    false => t!("common-right"),
                })
                .small()
                .outline()
                .disabled(!shown)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_controls_on_left(!left, cx));
                }))
                .into_any_element(),
        )
    }

    fn profile(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        // The service the account belongs to, named next to the region so the card says which
        // provider it is rather than a bare country code.
        let provider = self
            .session
            .read(cx)
            .providers()
            .find(|info| info.active)
            .map(|info| info.name.to_string());

        div()
            .flex()
            .items_center()
            .gap_4()
            .child(match self.session.read(cx).state() {
                SessionState::SignedIn(profile) => match &profile.avatar {
                    Some(avatar) => Avatar::new(Some(avatar.clone()))
                        .size(px(64.))
                        .into_any_element(),
                    None => Initials::new(profile.display_name.clone(), px(64.)).into_any_element(),
                },
                _ => Skeleton::new().size(px(64.)).circle().into_any_element(),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(match self.session.read(cx).state() {
                        SessionState::SignedIn(profile) => div()
                            .child(profile.display_name.clone())
                            .text_size(theme.text(Text::Large))
                            .font_weight(FontWeight::SEMIBOLD)
                            .into_any_element(),
                        _ => Skeleton::new().w(px(140.)).h(px(14.)).into_any_element(),
                    })
                    .child(match self.session.read(cx).state() {
                        SessionState::SignedIn(profile) => div()
                            .child(match &provider {
                                Some(provider) => t!(
                                    "settings-profile-account",
                                    provider = provider,
                                    account = &profile.id
                                ),
                                None => profile.id.clone().into(),
                            })
                            .text_color(muted)
                            .text_size(theme.text(Text::Small))
                            .into_any_element(),
                        _ => Skeleton::new().w(px(90.)).h(px(10.)).into_any_element(),
                    }),
            )
    }

    fn icons_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let chosen = self.settings.read(cx).icons().to_owned();
        let current = icons::pack(&chosen).unwrap_or_else(icons::active);

        let picker = Picker::new(PACKS, &self.popovers, current.title())
            .width(Picker::REGULAR)
            .items(icons::packs().map(|pack| {
                MenuItem::new(pack.id, pack.title())
                    .selected(pack.id == current.id)
                    .detail(samples(pack, muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |settings, cx| settings.set_icons(pack.id, cx));
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-icons"),
            t!("settings-icons-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn player_gradient_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let gradient = self.settings.read(cx).ambient();
        self.row(
            t!("settings-ambient"),
            t!("settings-ambient-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Switch::new("player-gradient", gradient)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_ambient(!gradient, cx);
                        settings.set_ambient_motion(false, cx);
                    });
                }))
                .into_any_element(),
        )
    }

    /// How the spectrum is drawn behind the fullscreen artwork, off included.
    fn visualizer_style_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let chosen = self.settings.read(cx).visualizer_style();

        let picker = Picker::new(VISUALIZER_STYLE, &self.popovers, chosen.label())
            .width(Picker::NARROW)
            .items(VisualizerStyle::ALL.map(|style| {
                MenuItem::new(style.id(), style.label())
                    .selected(style == chosen)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |settings, cx| settings.set_visualizer_style(style, cx));
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-visualizer"),
            t!("settings-visualizer-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn visualizer_absolute_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).visualizer_absolute();

        self.row(
            t!("settings-visualizer-absolute"),
            t!("settings-visualizer-absolute-detail"),
            muted,
            small,
            Switch::new("visualizer-absolute", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_visualizer_absolute(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn fullscreen_controls_autohide_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let chosen = self.settings.read(cx).fullscreen_controls_autohide();

        let picker = Picker::new(
            FULLSCREEN_CONTROLS_AUTOHIDE,
            &self.popovers,
            i18n::lookup(chosen.key(), None),
        )
        .width(Picker::NARROW)
        .items(FullscreenControlsAutohide::ALL.map(|fca| {
            MenuItem::new(fca.id(), i18n::lookup(fca.key(), None))
                .selected(fca == chosen)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_fullscreen_controls_autohide(fca, cx)
                    });
                    cx.notify();
                }))
        }));

        self.row(
            t!("settings-fullscreen-controls-autohide"),
            t!("settings-fullscreen-controls-autohide-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn os_fullscreen_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).os_fullscreen();

        self.row(
            t!("settings-os-fullscreen"),
            t!("settings-os-fullscreen-detail"),
            muted,
            small,
            Switch::new("os-fullscreen", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_os_fullscreen(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn motion_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let current = self.settings.read(cx).stillness();

        let picker = Picker::new(MOTION, &self.popovers, current.label())
            .width(Picker::NARROW)
            .items(Stillness::ALL.into_iter().map(|stillness| {
                MenuItem::new(stillness.id(), stillness.label())
                    .selected(current == stillness)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.update(cx, |settings, cx| {
                            settings.set_stillness(stillness, cx);
                        });
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-motion"),
            t!("settings-motion-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn pace_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let current = self.settings.read(cx).pace();

        let picker = Picker::new(PACE, &self.popovers, current.label())
            .width(Picker::NARROW)
            .items(Pace::ALL.into_iter().map(|pace| {
                MenuItem::new(pace.id(), pace.label())
                    .selected(current == pace)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |settings, cx| settings.set_pace(pace, cx));
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-pace"),
            t!("settings-pace-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn saver_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let current = self.settings.read(cx).saver();

        let picker = Picker::new(SAVER, &self.popovers, current.label())
            .width(Picker::NARROW)
            .items(Saver::ALL.into_iter().map(|saver| {
                MenuItem::new(saver.id(), saver.label())
                    .selected(current == saver)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |settings, cx| settings.set_saver(saver, cx));
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-saver"),
            t!("settings-saver-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn play_videos_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let on = self.settings.read(cx).play_videos();
        self.row(
            t!("settings-play-videos"),
            t!("settings-play-videos-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Switch::new("play-videos", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_play_videos(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn song_ambience_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let id = self
            .playback
            .read(cx)
            .track()
            .and_then(|track| track.id.clone());
        let on = id
            .as_deref()
            .is_some_and(|id| self.settings.read(cx).song_ambience(id));
        let switch = Switch::new("song-ambience", on)
            .disabled(id.is_none())
            .when_some(id, |switch, id| {
                switch.on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_song_ambience(id.clone(), !on, cx)
                    });
                }))
            });
        self.row(
            t!("settings-song-ambience"),
            t!("settings-song-ambience-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            switch.into_any_element(),
        )
    }

    fn playback_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.playback.read(cx).normalisation();

        self.row(
            t!("settings-normalisation"),
            t!("settings-normalisation-detail"),
            muted,
            small,
            Switch::new("normalisation", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.playback
                        .update(cx, |playback, cx| playback.set_normalisation(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn tray_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).close_to_tray();

        self.row(
            t!("settings-close-to-tray"),
            t!("settings-close-to-tray-detail"),
            muted,
            small,
            Switch::new("close-to-tray", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_close_to_tray(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn tray_icon_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).tray_icon();

        self.row(
            t!("settings-tray-icon"),
            t!("settings-tray-icon-detail"),
            muted,
            small,
            Switch::new("tray-icon", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_tray_icon(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn gapless_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.playback.read(cx).gapless();

        self.row(
            t!("settings-gapless"),
            t!("settings-gapless-detail"),
            muted,
            small,
            Switch::new("gapless", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.playback
                        .update(cx, |playback, cx| playback.set_gapless(!on, cx));
                }))
                .into_any_element(),
        )
    }

    /// A stepper from off to `MAX_CROSSFADE` seconds, shaped like the lyrics size row.
    fn crossfade_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let secs = self.playback.read(cx).crossfade();

        let step = move |suffix: &'static str, label: &'static str, wanted: u32| {
            Button::new(SharedString::from(format!("crossfade-{suffix}")))
                .label(label)
                .small()
                .outline()
                .disabled(wanted == secs)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.playback
                        .update(cx, |playback, cx| playback.set_crossfade(wanted, cx));
                    cx.notify();
                }))
        };

        let actions = div()
            .flex()
            .items_center()
            .gap_2()
            .child(step("shorter", "\u{2212}", secs.saturating_sub(1)))
            .child(div().child(t!("settings-crossfade-value", seconds = i64::from(secs))))
            .child(step(
                "longer",
                "+",
                (secs + 1).min(music::blend::MAX_CROSSFADE),
            ));

        self.row(
            t!("settings-crossfade"),
            t!("settings-crossfade-detail"),
            muted,
            small,
            actions.into_any_element(),
        )
    }

    fn skip_silence_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.playback.read(cx).skip_silence();

        self.row(
            t!("settings-skip-silence"),
            t!("settings-skip-silence-detail"),
            muted,
            small,
            Switch::new("skip-silence", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.playback
                        .update(cx, |playback, cx| playback.set_skip_silence(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn stay_awake_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).stay_awake();

        self.row(
            t!("settings-stay-awake"),
            t!("settings-stay-awake-detail"),
            muted,
            small,
            Switch::new("stay-awake", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_stay_awake(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn equalizer_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.playback.read(cx).equalizer();

        self.row(
            t!("settings-equalizer"),
            t!("settings-equalizer-detail"),
            muted,
            small,
            Switch::new("equalizer", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.playback
                        .update(cx, |playback, cx| playback.set_equalizer(!on, cx));
                }))
                .into_any_element(),
        )
    }

    /// The preset picker. It reads the current curve back, so a band moved by hand shows as
    /// Custom and a curve that happens to match a preset shows that preset's name.
    fn equalizer_preset_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let gains = self.playback.read(cx).equalizer_gains();
        let chosen = Preset::matching(&gains);
        let label = match chosen {
            Some(preset) => i18n::lookup(preset_key(preset), None),
            None => t!("settings-equalizer-custom"),
        };

        let picker = Picker::new(EQUALIZER_PRESETS, &self.popovers, label)
            .width(Picker::NARROW)
            .items(Preset::ALL.map(|preset| {
                MenuItem::new(preset.id(), i18n::lookup(preset_key(preset), None))
                    .selected(chosen == Some(preset))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.playback.update(cx, |playback, cx| {
                            playback.set_equalizer_gains(&preset.gains(), cx)
                        });
                        cx.notify();
                    }))
            }));

        self.row(
            t!("settings-equalizer-preset"),
            t!("settings-equalizer-preset-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    /// One vertical slider per band with its gain above and its frequency below. Shown only
    /// while the equalizer is on. Dragging writes straight through to the engines, so the
    /// change is heard as it is made.
    fn equalizer_bands_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let gains = self.playback.read(cx).equalizer_gains();
        let span = equalizer::MAX_GAIN - equalizer::MIN_GAIN;

        let columns = self.bands.iter().enumerate().map(|(band, state)| {
            let gain = gains[band];
            let fraction = (gain - equalizer::MIN_GAIN) / span;
            let slider = Scrubber::new(state, fraction)
                .vertical()
                .colors(theme.progress_bar, theme.muted, theme.foreground)
                .on_move(cx.listener(move |this, fraction: &f32, _, cx| {
                    let raw = equalizer::MIN_GAIN + fraction * span;
                    let gain = (raw / EQUALIZER_STEP).round() * EQUALIZER_STEP;
                    this.playback.update(cx, |playback, cx| {
                        playback.set_equalizer_gain(band, gain, cx)
                    });
                }));

            div()
                .flex()
                .flex_col()
                .flex_1()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(theme.text(Text::Tiny))
                        .text_color(theme.muted_foreground)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .line_height(relative(LEADING))
                        .child(t!("settings-equalizer-decibels", db = decibels(gain))),
                )
                .child(
                    div()
                        .h(theme.metrics.cover)
                        .flex()
                        .justify_center()
                        .child(slider),
                )
                .child(
                    div()
                        .text_size(theme.text(Text::Tiny))
                        .text_color(theme.muted_foreground)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .line_height(relative(LEADING))
                        .child(hertz(equalizer::FREQUENCIES[band])),
                )
        });

        Setting {
            title: t!("settings-group-equalizer"),
            detail: SharedString::default(),
            element: div()
                .flex()
                .w_full()
                .py_3()
                .children(columns)
                .into_any_element(),
        }
    }

    fn sleep_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).sleep_timer();

        let picker = Picker::plain(SLEEP, &self.popovers, t!("settings-sleep-configure"))
            .width(Picker::REGULAR)
            .selected(self.playback.read(cx).sleep().is_some())
            .items(match self.popovers.shows(SLEEP) {
                true => vec![self.sleep_dial(cx)],
                false => Vec::new(),
            });
        let action = div()
            .flex()
            .items_center()
            .gap_2()
            .when(on, |this| this.child(picker))
            .child(
                Switch::new("sleep-timer", on).on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_sleep_timer(!on, cx));
                    if on {
                        this.popovers.close();
                        this.playback
                            .update(cx, |playback, cx| playback.set_sleep(None, cx));
                    }
                })),
            );

        self.row(
            t!("settings-sleep"),
            t!("settings-sleep-detail"),
            muted,
            small,
            action.into_any_element(),
        )
    }

    /// The slider that arms the timer: off at the left, end of track at the right, minutes in
    /// between, with the quarter hours widened.
    fn sleep_dial(&self, cx: &mut Context<Self>) -> MenuItem {
        let theme = *cx.theme();
        let current = self
            .pending_sleep
            .unwrap_or_else(|| self.playback.read(cx).sleep());

        let dial = div()
            .flex()
            .flex_col()
            .w_full()
            .gap_2()
            .py_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_size(theme.text(Text::Small))
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(t!("settings-sleep")),
                    )
                    .child(sleep_label(current)),
            )
            .child(
                Scrubber::new(&self.sleep, sleep_slot(current) as f32 / SLEEP_LAST as f32)
                    .colors(
                        theme.progress_bar,
                        theme.muted_foreground.opacity(0.3),
                        theme.foreground,
                    )
                    .on_move(cx.listener(|this, fraction: &f32, _, cx| {
                        this.pending_sleep = Some(sleep_at_fraction(*fraction));
                        cx.notify();
                    }))
                    .on_release(cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        let Some(sleep) = this.pending_sleep.take() else {
                            return;
                        };
                        this.playback
                            .update(cx, |playback, cx| playback.set_sleep(sleep, cx));
                    })),
            );

        MenuItem::new("sleep-dial", "").content(dial)
    }

    /// Shows the current operation and its next available action.
    fn updates_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let updates = self.updates.read(cx);
        let (detail, label, action): (_, _, fn(&mut Updates, &mut Context<Updates>)) = match updates
            .state()
        {
            _ if !cfg!(target_os = "linux") => (
                t!("update-unsupported"),
                t!("settings-check-updates"),
                Updates::check,
            ),
            _ if !updates.installed() => (
                t!("update-source"),
                t!("settings-check-updates"),
                Updates::check,
            ),
            UpdateState::Quiet => (
                t!("update-idle"),
                t!("settings-check-updates"),
                Updates::check,
            ),
            UpdateState::Checking => (
                t!("update-checking"),
                t!("settings-check-updates"),
                Updates::check,
            ),
            UpdateState::Current => (
                t!("update-current"),
                t!("settings-check-updates"),
                Updates::check,
            ),
            UpdateState::Offered(release) => (
                t!("update-available", version = release.version.as_str()),
                t!("update-now"),
                Updates::install,
            ),
            UpdateState::Installing => (t!("update-working"), t!("update-now"), Updates::install),
            UpdateState::RollingBack => (
                t!("update-restoring"),
                t!("update-rollback-action"),
                Updates::rollback,
            ),
            UpdateState::Ready { hub_restarted } => (
                if *hub_restarted {
                    t!("update-ready-detail")
                } else {
                    t!("update-hub-failed")
                },
                t!("update-restart"),
                Updates::restart,
            ),
            UpdateState::Failed => (
                t!("update-failed-detail"),
                t!("settings-check-updates"),
                Updates::check,
            ),
        };

        self.row(
            t!("settings-tab-updates"),
            detail,
            theme.muted_foreground,
            theme.text(Text::Small),
            Button::new("check-updates")
                .label(label)
                .small()
                .outline()
                .disabled(!updates.installed() || updates.state().busy())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.updates.update(cx, action);
                }))
                .into_any_element(),
        )
    }

    /// Settings > YouTube Music account: who is connected and in which use, or Connect.
    fn account_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let account = music::youtube::account::load();
        let busy = self.account_task.is_some() || Sonora::global(cx).vault.read(cx).importing();
        let mode = account.as_ref().map(|account| {
            i18n::lookup(
                &format!("settings-account-mode-{}", account.mode.id()),
                None,
            )
            .to_string()
        });
        let detail = match (&self.account_error, &account) {
            (Some(error), _) => error.clone(),
            (None, Some(account)) => t!(
                "settings-account-connected",
                name = account.name.as_str(),
                mode = mode.as_deref().unwrap_or_default()
            ),
            (None, None) => t!("settings-account-detail"),
        };
        let mut actions = div().flex().gap_2();
        match &account {
            Some(account) => {
                if account.mode != music::youtube::account::AccountMode::Import {
                    actions = actions.child(
                        Button::new("account-import")
                            .label(match busy {
                                true => t!("settings-importing"),
                                false => t!("settings-account-import"),
                            })
                            .small()
                            .outline()
                            .disabled(busy)
                            .on_click(|_, _, cx| {
                                Sonora::global(cx)
                                    .vault
                                    .clone()
                                    .update(cx, |vault, cx| vault.import_account(true, cx));
                            }),
                    );
                }
                actions = actions.child(
                    Button::new("account-disconnect")
                        .label(t!("settings-account-disconnect"))
                        .small()
                        .ghost()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            music::youtube::account::forget();
                            this.account_error = None;
                            reconnect_youtube(cx);
                            cx.notify();
                        })),
                );
            }
            None => {
                actions = actions.child(
                    Button::new("account-connect")
                        .label(match busy {
                            true => t!("settings-importing"),
                            false => t!("settings-account-connect"),
                        })
                        .small()
                        .outline()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.account_input
                                .update(cx, |input, cx| input.set_text("", cx));
                            this.account_prompt = true;
                            this.account_error = None;
                            cx.notify();
                        })),
                );
            }
        }
        self.row(
            t!("settings-account"),
            detail,
            theme.muted_foreground,
            theme.text(Text::Small),
            actions.into_any_element(),
        )
    }

    /// Settings > Spotify account: use Spotify's library or copy its songs into Hikari.
    fn spotify_account_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let session = self.session.read(cx);
        let account = session
            .providers()
            .find(|provider| provider.slug == "spotify");
        let pending = account.as_ref().is_some_and(|provider| provider.pending);
        let stored = account.as_ref().is_some_and(|provider| provider.stored);
        let active = account.as_ref().is_some_and(|provider| provider.active);
        let busy = Sonora::global(cx).vault.read(cx).importing();
        let detail = match (
            pending,
            account.and_then(|provider| provider.error),
            session.state(),
        ) {
            (true, _, _) => t!("settings-spotify-account-pending"),
            (_, Some(error), _) => error.summary.into(),
            (_, _, SessionState::SignedIn(profile)) if stored && active => {
                t!(
                    "settings-spotify-account-connected",
                    name = &profile.display_name
                )
            }
            _ => t!("settings-spotify-account-detail"),
        };
        let label = if pending {
            t!("settings-spotify-account-cancel")
        } else if stored {
            t!("settings-account-disconnect")
        } else {
            t!("settings-spotify-account-connect")
        };
        self.row(
            t!("settings-spotify-account"),
            detail,
            theme.muted_foreground,
            theme.text(Text::Small),
            div()
                .flex()
                .gap_2()
                .when(!pending, |actions| {
                    actions.child(
                        Button::new("spotify-import")
                            .label(if busy {
                                t!("settings-importing")
                            } else {
                                t!("settings-spotify-account-import")
                            })
                            .small()
                            .outline()
                            .disabled(busy)
                            .on_click(|_, _, cx| {
                                Sonora::global(cx)
                                    .vault
                                    .clone()
                                    .update(cx, |vault, cx| vault.import_spotify(cx));
                            }),
                    )
                })
                .child(
                    Button::new("spotify-account")
                        .label(label)
                        .small()
                        .outline()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.session.update(cx, |session, cx| {
                                if pending {
                                    session.cancel_sign_in(cx);
                                } else if stored {
                                    session.forget("spotify", cx);
                                } else {
                                    session.sign_in("spotify", music::SignIn::Default, cx);
                                }
                            });
                        }))
                        .disabled(busy),
                )
                .into_any_element(),
        )
    }

    /// Settings > YouTube Music account > Use: import once, downloads only, or everything.
    fn account_mode_row(&self, cx: &mut Context<Self>) -> Setting {
        use music::youtube::account::AccountMode;
        let theme = *cx.theme();
        let current = match music::youtube::account::load() {
            Some(account) => account.mode.id().to_owned(),
            None => self.settings.read(cx).ytm_account_mode().to_owned(),
        };
        let label = |id: &str| i18n::lookup(&format!("settings-account-mode-{id}"), None);
        let picker = Picker::new(ACCOUNT_MODE, &self.popovers, label(&current)).items(
            [
                AccountMode::Import,
                AccountMode::Downloads,
                AccountMode::Full,
            ]
            .map(|mode| {
                MenuItem::new(mode.id(), label(mode.id()))
                    .selected(mode.id() == current)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.update(cx, |settings, cx| {
                            settings.set_ytm_account_mode(mode.id(), cx)
                        });
                        if music::youtube::account::load().is_some() {
                            if let Err(error) = music::youtube::account::set_mode(mode) {
                                this.account_error = Some(format!("{error:#}").into());
                            }
                            reconnect_youtube(cx);
                            if mode == AccountMode::Import {
                                Sonora::global(cx)
                                    .vault
                                    .clone()
                                    .update(cx, |vault, cx| vault.import_account(true, cx));
                            }
                        }
                        cx.notify();
                    }))
            }),
        );
        self.row(
            t!("settings-account-mode"),
            t!("settings-account-mode-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            picker.into_any_element(),
        )
    }

    /// The cookie paste: YouTube Music's Network tab steps, then Continue.
    fn account_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let provider = "YouTube Music";
        let steps = [
            "login-cookie-step-1",
            "login-cookie-step-2",
            "login-cookie-step-3",
            "login-cookie-step-4",
        ];
        Modal::new(
            "settings-account-prompt",
            t!("login-cookie-header-title", provider = provider),
        )
        .w(px(560.))
        .child(
            Button::new("account-open-site")
                .label(t!("login-cookie-open", provider = provider))
                .icon("icons/external-link.svg")
                .outline()
                .on_click(|_, _, cx| cx.open_url("https://music.youtube.com")),
        )
        .child(
            div().flex().flex_col().gap_1().children(
                steps
                    .iter()
                    .enumerate()
                    .map(|(at, key)| format!("{}. {}", at + 1, i18n::lookup(key, None))),
            ),
        )
        .child(
            div()
                .text_size(theme.text(Text::Small))
                .text_color(theme.muted_foreground)
                .child(t!("login-cookie-step-note")),
        )
        .child(self.account_input.clone())
        .action(
            Button::new("account-cancel")
                .ghost()
                .label(t!("common-cancel"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.account_prompt = false;
                    cx.notify();
                })),
        )
        .action(
            Button::new("account-submit")
                .primary()
                .label(t!("login-cookie-submit"))
                .on_click(cx.listener(|this, _, _, cx| this.connect_account(cx))),
        )
        .on_dismiss(cx.listener(|this, _, _, cx| {
            this.account_prompt = false;
            cx.notify();
        }))
    }

    fn connect_account(&mut self, cx: &mut Context<Self>) {
        use music::youtube::account::{self, AccountMode};
        let pasted = self.account_input.read(cx).text().to_string();
        self.account_input.update(cx, |input, cx| input.set_text("", cx));
        self.account_prompt = false;
        let mode = match self.settings.read(cx).ytm_account_mode() {
            "downloads" => AccountMode::Downloads,
            "full" => AccountMode::Full,
            _ => AccountMode::Import,
        };
        let io = cx.global::<Io>().clone();
        let connected = io.spawn(async move { account::connect(&pasted, mode).await });
        self.account_task = Some(cx.spawn(async move |this, cx| {
            let result = connected
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| format!("{error:#}")));
            this.update(cx, |this, cx| {
                this.account_task = None;
                match result {
                    Ok(account) => {
                        this.account_error = None;
                        reconnect_youtube(cx);
                        // Downloads only imports on request
                        if account.mode != AccountMode::Downloads {
                            Sonora::global(cx)
                                .vault
                                .clone()
                                .update(cx, |vault, cx| vault.import_account(true, cx));
                        }
                    }
                    Err(error) => this.account_error = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn download_likes_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let on = self.settings.read(cx).download_likes();
        self.row(
            t!("settings-download-likes"),
            t!("settings-download-likes-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Switch::new("download-likes", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_download_likes(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn auto_updates_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let on = self.settings.read(cx).check_updates();

        self.row(
            t!("settings-auto-updates"),
            t!("settings-auto-updates-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Switch::new("auto-updates", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_check_updates(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn update_notes_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let page = match self.updates.read(cx).state() {
            UpdateState::Offered(release) => Some(release.page.clone()),
            _ => None,
        };
        self.row(
            t!("update-notes"),
            t!("update-notes-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Button::new("release-notes")
                .label(t!("update-notes-open"))
                .small()
                .outline()
                .disabled(page.is_none())
                .on_click(move |_, _, cx| {
                    if let Some(page) = &page {
                        cx.open_url(page);
                    }
                })
                .into_any_element(),
        )
    }

    fn rollback_update_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        self.row(
            t!("update-rollback"),
            t!("update-rollback-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Button::new("restore-backup")
                .label(t!("update-rollback-action"))
                .small()
                .outline()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.updates.update(cx, Updates::rollback);
                }))
                .into_any_element(),
        )
    }

    /// Opens the current log file in whatever the system reads text with.
    /// The button is disabled when the platform names no state or cache folder to log into.
    fn log_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let path = state::log_file();

        self.row(
            t!("settings-log"),
            t!("settings-log-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Button::new("open-log")
                .label(t!("settings-log-open"))
                .small()
                .outline()
                .disabled(path.is_none())
                .on_click(move |_, _, _| {
                    let Some(path) = &path else { return };
                    if let Err(error) = open_path(path) {
                        log::warn!("settings: cannot open {}: {error}", path.display());
                    }
                })
                .into_any_element(),
        )
    }

    fn panel_lyrics_size_row(&self, cx: &mut Context<Self>) -> Setting {
        let scale = self.settings.read(cx).panel_lyrics_scale();

        self.lyrics_size_row(
            "panel-lyrics-size",
            "settings-panel-lyrics-size",
            "settings-panel-lyrics-size-detail",
            scale,
            |settings, scale, cx| settings.set_panel_lyrics_scale(scale, cx),
            cx,
        )
    }

    fn fullscreen_lyrics_size_row(&self, cx: &mut Context<Self>) -> Setting {
        let scale = self.settings.read(cx).fullscreen_lyrics_scale();

        self.lyrics_size_row(
            "fullscreen-lyrics-size",
            "settings-fullscreen-lyrics-size",
            "settings-fullscreen-lyrics-size-detail",
            scale,
            |settings, scale, cx| settings.set_fullscreen_lyrics_scale(scale, cx),
            cx,
        )
    }

    fn lyrics_size_row(
        &self,
        id: &'static str,
        title: &'static str,
        detail: &'static str,
        scale: f32,
        apply: fn(&mut AppSettings, f32, &mut Context<AppSettings>),
        cx: &mut Context<Self>,
    ) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);

        let step = move |suffix: &'static str, label: &'static str, delta: f32| {
            let wanted = (scale + delta).clamp(MIN_LYRICS_SCALE, MAX_LYRICS_SCALE);

            Button::new(SharedString::from(format!("{id}-{suffix}")))
                .label(label)
                .small()
                .outline()
                .disabled(wanted == scale)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| apply(settings, wanted, cx));
                    cx.notify();
                }))
        };

        let actions = div()
            .flex()
            .items_center()
            .gap_2()
            .child(step("smaller", "\u{2212}", -0.1))
            .child(div().child(t!(
                "settings-lyrics-size-value",
                size = (scale * 100.).round() as i64
            )))
            .child(step("larger", "+", 0.1));

        self.row(
            i18n::lookup(title, None),
            i18n::lookup(detail, None),
            muted,
            small,
            actions.into_any_element(),
        )
    }

    fn discord_slots(&self, cx: &App) -> Vec<Slot> {
        let mut slots = vec![Slot::Title("settings-group-discord"), Slot::Discord];
        if self.settings.read(cx).discord_presence() {
            slots.push(Slot::DiscordName);
            slots.push(Slot::DiscordShowPaused);
            slots.push(Slot::DiscordBadge);
            slots.push(Slot::DiscordAnonymous);
            slots.push(Slot::DiscordButtons);
        }
        slots
    }

    fn discord_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).discord_presence();

        self.row(
            t!("settings-discord"),
            t!("settings-discord-detail"),
            muted,
            small,
            Switch::new("discord", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_discord_presence(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn discord_name_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let chosen = self.settings.read(cx).discord_name();

        let picker = Picker::new(
            DISCORD_NAME,
            &self.popovers,
            i18n::lookup(chosen.key(), None),
        )
        .width(Picker::NARROW)
        .items(DiscordName::ALL.map(|name| {
            MenuItem::new(name.id(), i18n::lookup(name.key(), None))
                .selected(name == chosen)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_discord_name(name, cx));
                    cx.notify();
                }))
        }));

        self.row(
            t!("settings-discord-name"),
            t!("settings-discord-name-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn discord_show_paused_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).discord_show_paused();

        self.row(
            t!("settings-discord-show-paused"),
            t!("settings-discord-show-paused-detail"),
            muted,
            small,
            Switch::new("discord-show-paused", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_discord_show_paused(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn discord_badge_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).discord_badge();

        self.row(
            t!("settings-discord-badge"),
            t!("settings-discord-badge-detail"),
            muted,
            small,
            Switch::new("discord-badge", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_discord_badge(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn artwork_for_local_files_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).artwork_for_local_files();

        self.row(
            t!("settings-artwork-for-local-files"),
            t!("settings-artwork-for-local-files-detail"),
            muted,
            small,
            Switch::new("artwork-for-local-files", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_artwork_for_local_files(!on, cx)
                    });
                }))
                .into_any_element(),
        )
    }

    fn discord_anonymous_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).discord_without_details();

        self.row(
            t!("settings-discord-anonymous"),
            t!("settings-discord-anonymous-detail"),
            muted,
            small,
            Switch::new("discord-anonymous", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_discord_without_details(!on, cx)
                    });
                }))
                .into_any_element(),
        )
    }

    fn discord_buttons_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let settings = self.settings.read(cx);
        let sonora = settings.discord_sonora_button();
        let provider = settings.discord_provider_button();

        let picker = Picker::new(
            DISCORD_BUTTONS,
            &self.popovers,
            t!("settings-discord-buttons-pick"),
        )
        .width(Picker::NARROW)
        .sticky()
        .item(
            MenuItem::new(
                "discord-button-provider",
                t!("settings-discord-name-provider"),
            )
            .selected(provider)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.settings.update(cx, |settings, cx| {
                    settings.set_discord_provider_button(!provider, cx)
                });
                cx.notify();
            })),
        )
        .item(
            MenuItem::new("discord-button-sonora", t!("settings-discord-name-sonora"))
                .selected(sonora)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_discord_sonora_button(!sonora, cx)
                    });
                    cx.notify();
                })),
        );

        self.row(
            t!("settings-discord-buttons"),
            t!("settings-discord-buttons-detail"),
            muted,
            small,
            picker.into_any_element(),
        )
    }

    fn lyrics_for_local_files_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).lyrics_for_local_files();

        self.row(
            t!("settings-lyrics-for-local-files"),
            t!("settings-lyrics-for-local-files-detail"),
            muted,
            small,
            Switch::new("lyrics-for-local-files", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_lyrics_for_local_files(!on, cx)
                    });
                }))
                .into_any_element(),
        )
    }

    fn lyrics_providers_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let settings = self.settings.read(cx);
        let providers = [
            (music::lyrics::LOCAL, "settings-lyrics-provider-local"),
            ("Spotify", "settings-lyrics-provider-spotify"),
            ("YouTube Music", "settings-lyrics-provider-youtube"),
            ("Apple Music", "settings-lyrics-provider-apple-music"),
            ("Musixmatch", "settings-lyrics-provider-musixmatch"),
            ("LrcLib", "settings-lyrics-provider-lrclib"),
            ("Kugou", "settings-lyrics-provider-kugou"),
            ("NetEase", "settings-lyrics-provider-netease"),
        ];
        let count = providers
            .iter()
            .filter(|(provider, _)| settings.lyrics_provider_enabled(provider))
            .count();
        let picker = Picker::new(
            "lyrics-providers",
            &self.popovers,
            t!("settings-lyrics-providers-selected", count = count),
        )
        .sticky()
        .items(providers.map(|(provider, label)| {
            MenuItem::new(label, i18n::lookup(label, None))
                .selected(settings.lyrics_provider_enabled(provider))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        let enabled = settings.lyrics_provider_enabled(provider);
                        settings.set_lyrics_provider(provider, !enabled, cx);
                    });
                }))
        }));
        self.row(
            t!("settings-lyrics-providers"),
            t!("settings-lyrics-providers-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            picker.into_any_element(),
        )
    }

    fn prefer_local_lyrics_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).prefer_local_lyrics();

        self.row(
            t!("settings-prefer-local-lyrics"),
            t!("settings-prefer-local-lyrics-detail"),
            muted,
            small,
            Switch::new("prefer-local-lyrics", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_prefer_local_lyrics(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn karaoke_lyrics_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).karaoke_lyrics();

        self.row(
            t!("settings-karaoke-lyrics"),
            t!("settings-karaoke-lyrics-detail"),
            muted,
            small,
            Switch::new("karaoke-lyrics", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_karaoke_lyrics(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn blur_lyrics_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let on = self.settings.read(cx).blur_lyrics();

        self.row(
            t!("settings-blur-lyrics"),
            t!("settings-blur-lyrics-detail"),
            muted,
            small,
            Switch::new("blur-lyrics", on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings
                        .update(cx, |settings, cx| settings.set_blur_lyrics(!on, cx));
                }))
                .into_any_element(),
        )
    }

    fn romanized_lyrics_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let settings = self.settings.read(cx);
        let on = settings.romanized_lyrics();
        let scripts = settings.romanization_scripts();
        let picker = Picker::new(
            "romanization-scripts",
            &self.popovers,
            t!("settings-romanization-writing-systems"),
        )
        .width(Picker::REGULAR)
        .sticky()
        .items(WritingSystem::ALL.map(|writing_system| {
            let (id, label) = romanization_script_copy(writing_system);
            let selected = scripts.contains(writing_system);
            MenuItem::new(id, i18n::lookup(label, None))
                .selected(selected)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_romanization_script(writing_system, !selected, cx);
                    });
                }))
        }));
        let action = div()
            .flex()
            .items_center()
            .gap_2()
            .when(on, |this| this.child(picker))
            .child(Switch::new("romanized-lyrics", on).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.settings.update(cx, |settings, cx| {
                        settings.set_romanized_lyrics(!on, cx);
                    });
                },
            )));

        self.row(
            t!("settings-romanized-lyrics"),
            t!("settings-romanized-lyrics-detail"),
            muted,
            small,
            action.into_any_element(),
        )
    }

    fn local_folder_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);
        let paths = self.session.read(cx).local_paths();

        let add = local::choose_button("add-local-folder")
            .label(t!("settings-add-folder"))
            .icon("icons/plus.svg")
            .small()
            .outline();

        let scan = Scan::global(cx).read(cx);
        let scanning = scan.progress();
        // Until the walk is over there is no total to be a fraction of, and on a network share
        // that is the longest part, so it says so rather than showing nothing.
        let note = match (scanning, scan.done()) {
            (Some(progress), _) => Some(match progress.percent() {
                Some(percent) => t!("settings-scan-progress", percent = percent),
                None => t!("settings-scan-walking"),
            }),
            (None, Some(took)) => Some(t!("settings-scan-done", seconds = text::lapsed(took))),
            (None, None) => None,
        };
        let note = note.map(|text| {
            div()
                .text_color(muted)
                .text_size(small)
                .child(text)
                .into_any_element()
        });

        let rescan = (!paths.is_empty()).then(|| {
            Button::new("rescan-local-folder")
                .label(t!("settings-rescan"))
                .small()
                .ghost()
                .disabled(scanning.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.rescan_local_folder(cx)))
        });

        let Setting {
            title,
            detail,
            element: header,
        } = self.row(
            t!("settings-local-folder"),
            match paths.is_empty() {
                true => t!("settings-local-folder-empty"),
                false => SharedString::default(),
            },
            muted,
            small,
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(note)
                .child(add)
                .children(rescan)
                .into_any_element(),
        );

        let element =
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(header)
                .children((!paths.is_empty()).then(|| {
                    div().flex().flex_col().gap_1().pb_2().children(
                        paths.into_iter().enumerate().map(|(index, path)| {
                            Self::local_folder_item(index, path, muted, small, &mut *cx)
                        }),
                    )
                }))
                .into_any_element();

        Setting {
            title,
            detail,
            element,
        }
    }

    fn local_folder_item(
        index: usize,
        path: String,
        muted: gpui::Hsla,
        small: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(("local-folder-item", index))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(muted)
                    .text_size(small)
                    .child(SharedString::from(path.clone())),
            )
            .child(
                Button::new(("remove-local-folder", index))
                    .ghost()
                    .small()
                    .icon("icons/x.svg")
                    .tooltip("settings-remove-folder")
                    .tint(muted)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_local_folder(path.clone(), cx)
                    })),
            )
            .into_any_element()
    }

    fn rescan_local_folder(&mut self, cx: &mut Context<Self>) {
        Scan::global(cx).update(cx, |scan, _| scan.asked());
        Sonora::global(cx)
            .library
            .clone()
            .update(cx, |library, cx| library.rescan_local(true, cx));
    }

    fn remove_local_folder(&mut self, path: String, cx: &mut Context<Self>) {
        Sonora::global(cx)
            .library
            .clone()
            .update(cx, |library, cx| {
                library.remove_local_folder(PathBuf::from(path), cx)
            });
    }

    /// One row per scrobbling service, in the order `music::scrobble` lists them.
    fn scrobble_slots(&self, cx: &App) -> Vec<Slot> {
        let services = self.scrobbling.read(cx).rows().len();
        (0..services).map(Slot::Scrobble).collect()
    }

    fn scrobble_row(&self, index: usize, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();
        let muted = theme.muted_foreground;
        let small = theme.text(Text::Small);

        let row = &self.scrobbling.read(cx).rows()[index];
        let service = row.id();
        let link = row.link();
        let linked = row.linked();
        let linking = row.linking();
        let enabled = row.enabled();
        let title = i18n::lookup(&format!("settings-{service}"), None);
        let detail = match row.state() {
            ScrobbleState::Off => t!("settings-scrobble-off"),
            ScrobbleState::Linking => t!("settings-scrobble-waiting"),
            ScrobbleState::On(name) => match name.is_empty() {
                true => t!("settings-scrobble-on"),
                false => t!("settings-scrobble-as", name = name.as_ref()),
            },
            ScrobbleState::Failed(key) => i18n::lookup(key, None),
        };

        let action = match linked {
            true => div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Switch::new(
                        SharedString::from(format!("scrobble-on-{service}")),
                        enabled,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scrobbling.update(cx, |scrobbling, cx| {
                            scrobbling.set_enabled(service, !enabled, cx)
                        });
                    })),
                )
                .child(
                    Button::new(SharedString::from(format!("scrobble-unlink-{service}")))
                        .label(t!("settings-scrobble-disconnect"))
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.scrobbling
                                .update(cx, |scrobbling, cx| scrobbling.disconnect(service, cx));
                        })),
                )
                .into_any_element(),
            false => match linking {
                true => Button::new(SharedString::from(format!("scrobble-cancel-{service}")))
                    .label(t!("common-cancel"))
                    .small()
                    .outline()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.scrobbling
                            .update(cx, |scrobbling, cx| scrobbling.cancel(cx));
                    }))
                    .into_any_element(),
                false => Button::new(SharedString::from(format!("scrobble-link-{service}")))
                    .label(t!("settings-scrobble-connect"))
                    .small()
                    .outline()
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.open_scrobble(service, link, cx)),
                    )
                    .into_any_element(),
            },
        };

        self.row(title, detail, muted, small, action)
    }

    /// Starts a link. A service with nothing to type goes straight to the browser; the rest put
    /// up the dialog with whatever was stored last time already in the fields.
    fn open_scrobble(&mut self, service: &'static str, link: Link, cx: &mut Context<Self>) {
        let account = self.settings.read(cx).account(service);
        let (first, second) = match link {
            Link::Browser => {
                return self.scrobbling.update(cx, |scrobbling, cx| {
                    scrobbling.connect(service, Secret::None, cx)
                });
            }
            Link::Keys => (
                Field {
                    hint: "settings-scrobble-key",
                    value: account.key,
                    masked: false,
                },
                Some(Field {
                    hint: "settings-scrobble-secret",
                    value: account.secret,
                    masked: true,
                }),
            ),
            Link::Token => (
                Field {
                    hint: "settings-scrobble-token",
                    value: account.session,
                    masked: true,
                },
                None,
            ),
            Link::Server => (
                Field {
                    hint: "settings-scrobble-server",
                    value: account.server,
                    masked: false,
                },
                Some(Field {
                    hint: "settings-scrobble-key",
                    value: account.session,
                    masked: true,
                }),
            ),
        };

        self.scrobble_first.update(cx, |input, cx| {
            input.set_hint(first.hint, cx);
            input.set_masked(first.masked, cx);
            input.set_text(first.value, cx);
        });
        if let Some(second) = second {
            self.scrobble_second.update(cx, |input, cx| {
                input.set_hint(second.hint, cx);
                input.set_masked(second.masked, cx);
                input.set_text(second.value, cx);
            });
        }
        self.scrobble_prompt = Some(service);
        cx.notify();
    }

    fn link_scrobble(&mut self, service: &'static str, link: Link, cx: &mut Context<Self>) {
        let first = self.scrobble_first.read(cx).text().to_string();
        let second = self.scrobble_second.read(cx).text().to_string();
        let secret = match link {
            Link::Browser => Secret::None,
            Link::Keys => Secret::Keys {
                key: first,
                secret: second,
            },
            Link::Token => Secret::Token(first),
            Link::Server => Secret::Server {
                url: first,
                key: second,
            },
        };

        self.scrobble_prompt = None;
        self.scrobbling
            .update(cx, |scrobbling, cx| scrobbling.connect(service, secret, cx));
    }

    fn scrobble_modal(&self, service: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let row = self
            .scrobbling
            .read(cx)
            .rows()
            .iter()
            .find(|row| row.id() == service);
        let link = row.map(|row| row.link()).unwrap_or(Link::Token);
        let signup = row.and_then(|row| row.signup());
        let title = i18n::lookup(&format!("settings-{service}"), None);
        let request = match link {
            Link::Token => "settings-scrobble-token-request",
            _ => "settings-scrobble-request",
        };

        Modal::new(
            "settings-scrobble-prompt",
            t!("settings-scrobble-title", service = title.as_ref()),
        )
        .w(px(560.))
        .detail(i18n::lookup(&format!("settings-{service}-detail"), None))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(self.scrobble_first.clone())
                .when(link != Link::Token, |this| {
                    this.child(self.scrobble_second.clone())
                }),
        )
        .when_some(signup, |this, url| {
            this.action(
                Button::new("settings-scrobble-request")
                    .ghost()
                    .label(i18n::lookup(request, None))
                    .on_click(move |_, _, cx| cx.open_url(url)),
            )
        })
        .action(
            Button::new("settings-scrobble-cancel")
                .ghost()
                .label(t!("common-cancel"))
                .on_click(cx.listener(|this, _, _, cx| this.close_scrobble(cx))),
        )
        .action(
            Button::new("settings-scrobble-submit")
                .primary()
                .label(t!("settings-scrobble-connect"))
                .on_click(cx.listener(move |this, _, _, cx| this.link_scrobble(service, link, cx))),
        )
        .on_dismiss(cx.listener(|this, _, _, cx| this.close_scrobble(cx)))
    }

    fn close_scrobble(&mut self, cx: &mut Context<Self>) {
        self.scrobble_prompt = None;
        cx.notify();
    }

    /// Closes the dialog that is up, the way clicking outside it does.
    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.scrobble_prompt.is_some() {
            self.close_scrobble(cx);
        }
        if self.account_prompt {
            self.account_prompt = false;
            cx.notify();
        }
    }

    fn version_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();

        self.row(
            t!("settings-version"),
            t!("settings-version-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            div().child(Updates::version()).into_any_element(),
        )
    }

    fn license_row(&self, cx: &mut Context<Self>) -> Setting {
        let theme = *cx.theme();

        self.row(
            t!("settings-license"),
            t!("settings-license-detail"),
            theme.muted_foreground,
            theme.text(Text::Small),
            Button::new("license")
                .label(t!("settings-license-view"))
                .small()
                .outline()
                .icon("icons/link.svg")
                .on_click(|_, _, cx| cx.open_url(LICENSE_URL))
                .into_any_element(),
        )
    }

    fn notice(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();

        div()
            .text_color(theme.muted_foreground)
            .text_size(theme.text(Text::Small))
            .child(t!("settings-notice"))
    }

    fn row(
        &self,
        title: SharedString,
        detail: SharedString,
        muted: gpui::Hsla,
        small: Pixels,
        action: gpui::AnyElement,
    ) -> Setting {
        // The deck measures this row from `standard_height`, so both lines pin themselves to
        // that leading and truncate to one, and an empty detail still keeps its line.
        let detail_line = px((small / px(1.) * LEADING).round());
        let element = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .py_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .line_height(relative(LEADING))
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .min_h(detail_line)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .line_height(relative(LEADING))
                            .text_color(muted)
                            .text_size(small)
                            .child(detail.clone()),
                    ),
            )
            .child(div().flex_none().child(action))
            .into_any_element();

        Setting {
            title,
            detail,
            element,
        }
    }
}

fn romanization_script_copy(writing_system: WritingSystem) -> (&'static str, &'static str) {
    match writing_system {
        WritingSystem::Japanese => ("romanization-japanese", "settings-romanization-japanese"),
        WritingSystem::Chinese => ("romanization-chinese", "settings-romanization-chinese"),
        WritingSystem::Korean => ("romanization-korean", "settings-romanization-korean"),
        WritingSystem::Cyrillic => ("romanization-cyrillic", "settings-romanization-cyrillic"),
        WritingSystem::Greek => ("romanization-greek", "settings-romanization-greek"),
        WritingSystem::Arabic => ("romanization-arabic", "settings-romanization-arabic"),
        WritingSystem::Other => ("romanization-other", "settings-romanization-other"),
    }
}

fn samples(pack: &'static icons::Pack, tint: gpui::Hsla) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .children(icons::SAMPLES.iter().map(|name| {
            svg()
                .path(icons::shown(pack, name))
                .size(px(14.))
                .flex_none()
                .text_color(tint)
        }))
}

/// Hands a file to the system's default application for it, without waiting on that program.
fn open_path(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(path)
        .spawn()?;

    #[cfg(target_os = "macos")]
    Command::new("open").arg(path).spawn()?;

    #[cfg(target_os = "linux")]
    Command::new("xdg-open").arg(path).spawn()?;

    Ok(())
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = self.searching();
        // a search can list the typeface row from any category
        let in_appearance = self.tab == SettingsTab::Appearance || searching;
        let picking_typefaces = self.popovers.shows(TYPEFACES);
        if (in_appearance || picking_typefaces) && self.installed.is_none() && !self.loading_fonts {
            self.loading_fonts = true;
            let text_system = cx.text_system().clone();
            let io = Io::global(cx);
            self.font_task = Some(cx.spawn(async move |this, cx| {
                let names = io
                    .spawn_blocking(move || usable_fonts(text_system))
                    .await
                    .unwrap_or_default();
                this.update(cx, |this, cx| {
                    this.installed = Some(names);
                    this.loading_fonts = false;
                    this.font_task = None;
                    // the picker may already be open on an empty list: put the
                    // cursor on the chosen face now that it can be found
                    if this.popovers.shows(TYPEFACES) {
                        let chosen = this.settings.read(cx).font();
                        let place = this
                            .typeface_entries()
                            .iter()
                            .position(|name| name.as_ref() == chosen);
                        this.typefaces.place(place, cx);
                    }
                    cx.notify();
                })
                .ok();
            }));
        }

        let picking_languages = self.popovers.shows(LANGUAGES);
        if picking_languages {
            let chosen_language = self.settings.read(cx).language();
            let language_selected = Language::ALL
                .into_iter()
                .position(|language| language.id() == chosen_language)
                .map(|place| place + 1)
                .or(Some(0));
            self.languages.sync(true, language_selected, window, cx);
        } else {
            self.languages.sync(false, None, window, cx);
        }

        if picking_typefaces {
            let chosen_typeface = self.settings.read(cx).font();
            let typeface_selected = self
                .typeface_entries()
                .iter()
                .position(|name| name.as_ref() == chosen_typeface);
            self.typefaces.sync(true, typeface_selected, window, cx);
        } else {
            self.typefaces.sync(false, None, window, cx);
        }

        // a dialog takes the key focus, since escape only reaches the page from inside it
        let dialog = self.scrobble_prompt.is_some() || self.account_prompt;
        match (dialog, self.grabbed) {
            (true, false) => {
                window.focus(&self.focus, cx);
                self.grabbed = true;
            }
            (false, true) => self.grabbed = false,
            _ => {}
        }

        let general = self.tab == SettingsTab::General && !searching;
        let updates = self.tab == SettingsTab::Updates && !searching;
        let view = cx.entity().downgrade();

        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| {
                cx.stop_propagation();
                this.escape(cx);
            }))
            // the padding, the fade and the scrollbar all hang off the header's measured
            // height, so the page sits out the first frame rather than snapping into place
            .when(!self.header_measured, |this| this.invisible())
            .child(
                Scroller::new("settings", &self.scrollbar)
                    .flex()
                    .flex_col()
                    .items_center()
                    // the rows dissolve over the header's height as they scroll up beneath
                    // it, the way the verse sheet fades its edges, so no sharp content ever
                    // sits over the blur. The tail reaches past the header so the handoff
                    // has no hard edge.
                    .when(effects(), |this| {
                        this.fade_edges(self.header_height + HEADER_FADE_TAIL, px(0.))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_6()
                            .w_full()
                            .max_w(WIDTH)
                            .px_6()
                            .pb_6()
                            .pt(self.header_height)
                            // every child stretches across the column, so the widest is the
                            // width the rows are laid out at
                            .on_children_prepainted(move |bounds, _, cx| {
                                let Some(width) = bounds
                                    .iter()
                                    .map(|bounds| bounds.size.width)
                                    .reduce(Pixels::max)
                                else {
                                    return;
                                };
                                view.update(cx, |view, cx| view.set_column(width, cx)).ok();
                            })
                            .when(general, |this| {
                                this.child(self.profile(cx))
                                    .child(Separator::horizontal().w_full())
                            })
                            .child(self.panel(window, cx))
                            .when(updates, |this| this.child(self.notice(cx))),
                    ),
            )
            .when(self.account_prompt, |this| {
                this.child(self.account_modal(cx).into_any_element())
            })
            .when_some(self.scrobble_prompt, |this, service| {
                this.child(self.scrobble_modal(service, cx).into_any_element())
            })
    }
}

/// The search field and the category bar over the settings page. `Workspace` floats it over
/// the page, outside the transition, so a category switch fades the rows and nothing else, and
/// the rows scroll beneath it. It reads the page's state, writes back through
/// `SettingsView::select`, and reports its height so the page can start below it.
pub struct SettingsHeader {
    view: Entity<SettingsView>,
    /// The category clicked last, kept free of the hover shade until the pointer leaves it,
    /// so the change of selection never flashes.
    calm: Option<SettingsTab>,
}

impl SettingsHeader {
    pub fn new(view: Entity<SettingsView>, cx: &mut Context<Self>) -> Self {
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        Self { view, calm: None }
    }
}

impl Render for SettingsHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.view.read(cx);
        let search = page.search.clone();
        let chosen = page.tab;
        let searching = page.searching();
        let height = page.header_height;
        let calm = self.calm;
        let view = self.view.clone();
        let theme = *cx.theme();

        // a search lights no category, since its rows come from all of them, and picking
        // one ends the search
        let categories = TabBar::new("settings-categories")
            .max_w_full()
            .blurred()
            .items(SettingsTab::ALL.map(|tab| {
                Button::new(tab.id())
                    .label(i18n::lookup(tab.key(), None))
                    .icon(tab.icon())
                    .small()
                    .ghost()
                    .selected(!searching && tab == chosen)
                    .when(calm == Some(tab), Button::hoverless)
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if !hovered && this.calm == Some(tab) {
                            this.calm = None;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.calm = Some(tab);
                        this.view.update(cx, |view, cx| view.select(tab, cx));
                        navigate(Destination::Settings(tab), cx);
                    }))
            }));

        div()
            .relative()
            .flex()
            .justify_center()
            .px_6()
            // the veil is absolute and takes the header's own size, so the last child, the
            // column, is the one to measure
            .on_children_prepainted(move |bounds, _, cx| {
                let Some(height) = bounds.last().map(|bounds| bounds.size.height) else {
                    return;
                };
                view.update(cx, |view, cx| view.set_header_height(height, cx));
            })
            // The haze follows the window: a see-through page has content of its own passing
            // under the header and reads worse without it. Only the flat fallback is dropped
            // there, since a solid band over a see-through page is a slab.
            .when(effects() || !theme.transparent, |this| {
                this.child(veil(
                    Edge::Top,
                    height,
                    HEADER_BLUR,
                    theme.background,
                    None,
                    window,
                ))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .max_w(WIDTH)
                    .gap_2()
                    .pt_6()
                    .pb_6()
                    .child(search)
                    .child(div().flex().justify_center().child(categories)),
            )
    }
}

fn usable_fonts(text_system: std::sync::Arc<gpui::TextSystem>) -> Vec<SharedString> {
    let mut names = text_system.all_font_names();
    names.sort_unstable();
    names.dedup();

    names
        .into_iter()
        .filter(|name| !name.starts_with('.'))
        .map(SharedString::from)
        .collect()
}

fn sleep_slot(sleep: Option<Sleep>) -> usize {
    match sleep {
        None => 0,
        Some(Sleep::EndOfTrack) => SLEEP_LAST,
        Some(Sleep::After(after)) => minute_slot(after.as_secs() / 60),
    }
}

fn sleep_at_fraction(fraction: f32) -> Option<Sleep> {
    let slot = (fraction.clamp(0., 1.) * SLEEP_LAST as f32).round() as usize;
    match slot {
        0 => None,
        SLEEP_LAST => Some(Sleep::EndOfTrack),
        slot => Some(Sleep::After(Duration::from_secs(slot_minute(slot) * 60))),
    }
}

fn minute_slot(minutes: u64) -> usize {
    let minutes = minutes.clamp(1, SLEEP_MAX_MINUTES);
    let earlier_magnets = SLEEP_MAGNETS
        .iter()
        .filter(|magnet| **magnet < minutes)
        .count();
    let width = match SLEEP_MAGNETS.contains(&minutes) {
        true => SLEEP_MAGNET_WEIGHT,
        false => 1,
    };
    minutes as usize + earlier_magnets * (SLEEP_MAGNET_WEIGHT - 1) + (width - 1) / 2
}

fn slot_minute(slot: usize) -> u64 {
    let mut first = 1;
    for minute in 1..=SLEEP_MAX_MINUTES {
        let width = match SLEEP_MAGNETS.contains(&minute) {
            true => SLEEP_MAGNET_WEIGHT,
            false => 1,
        };
        if slot < first + width {
            return minute;
        }
        first += width;
    }
    SLEEP_MAX_MINUTES
}

fn sleep_label(sleep: Option<Sleep>) -> SharedString {
    match sleep {
        Some(Sleep::EndOfTrack) => t!("settings-sleep-end-of-track"),
        Some(Sleep::After(after)) => t!("settings-sleep-minutes", count = after.as_secs() / 60),
        None => t!("settings-sleep-off"),
    }
}

fn preset_key(preset: Preset) -> &'static str {
    match preset {
        Preset::Flat => "settings-equalizer-flat",
        Preset::BassBoost => "settings-equalizer-bass-boost",
        Preset::BassReducer => "settings-equalizer-bass-reducer",
        Preset::TrebleBoost => "settings-equalizer-treble-boost",
        Preset::Vocal => "settings-equalizer-vocal",
        Preset::Rock => "settings-equalizer-rock",
        Preset::Pop => "settings-equalizer-pop",
        Preset::Jazz => "settings-equalizer-jazz",
        Preset::Classical => "settings-equalizer-classical",
        Preset::Electronic => "settings-equalizer-electronic",
        Preset::Acoustic => "settings-equalizer-acoustic",
        Preset::Loudness => "settings-equalizer-loudness",
    }
}

/// A band gain as the readout shows it: signed, with the decimal only when it is not zero.
fn decibels(gain: f32) -> String {
    match gain == 0. {
        true => "0".to_owned(),
        false => format!("{gain:+}"),
    }
}

/// A band's centre frequency in hertz below a kilohertz and in kilohertz from there on.
fn hertz(frequency: f32) -> SharedString {
    match frequency >= 1_000. {
        true => t!(
            "settings-equalizer-kilohertz",
            khz = (frequency / 1_000.).round() as i64
        ),
        false => t!("settings-equalizer-hertz", hz = frequency.round() as i64),
    }
}

/// Asks for a new music folder, then moves every download there once the listener confirms.
fn change_music_folder(cx: &mut App) {
    let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = receiver.await else {
            return;
        };
        let Some(folder) = paths.into_iter().next() else {
            return;
        };
        cx.update(|cx| {
            let vault = Sonora::global(cx).vault.clone();
            let count = vault.read(cx).placed_count();
            let shown = folder.display().to_string().into();
            crate::shared::confirm::Confirm::ask(
                crate::shared::confirm::Kind::MoveMusic {
                    folder: shown,
                    count,
                },
                move |cx| vault.update(cx, |vault, cx| vault.relocate(folder, cx)),
                cx,
            );
        });
    })
    .detach();
}

/// Asks for an extracted Takeout folder and imports it into the current profile.
fn import_takeout(cx: &mut App) {
    let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = receiver.await else {
            return;
        };
        let Some(folder) = paths.into_iter().next() else {
            return;
        };
        cx.update(|cx| {
            let vault = Sonora::global(cx).vault.clone();
            vault.update(cx, |vault, cx| vault.import_takeout(folder, cx));
        });
    })
    .detach();
}

/// Asks for a folder, counts its audio files, and imports it once the listener confirms the
/// folder and the count.
fn import_folder(cx: &mut App) {
    let profile = Sonora::global(cx).vault.read(cx).profile(cx);
    let executor = cx.background_executor().clone();
    let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = receiver.await else {
            return;
        };
        let Some(folder) = paths.into_iter().next() else {
            return;
        };
        let plan = executor
            .spawn(async move { music::import::ImportPlan::prepare(&folder) })
            .await;
        cx.update(|cx| {
            let plan = match plan {
                Ok(plan) => plan,
                Err(error) => {
                    state::Toasts::about(
                        state::Outcome::Failed,
                        "toast-import-failed",
                        format!("{error:#}"),
                        cx,
                    );
                    return;
                }
            };
            let shown = plan.source.display().to_string().into();
            let count = plan.len();
            crate::shared::confirm::Confirm::ask(
                crate::shared::confirm::Kind::Import {
                    folder: shown,
                    count,
                },
                move |cx| {
                    let vault = Sonora::global(cx).vault.clone();
                    vault.update(cx, |vault, cx| vault.import(plan, profile, cx));
                },
                cx,
            );
        });
    })
    .detach();
}

/// Rebuilds the YouTube session, so a connected, changed or forgotten account takes effect.
fn reconnect_youtube(cx: &mut App) {
    let session = Sonora::global(cx).session.clone();
    session.update(cx, |session, cx| {
        if session.provider_slug() != Some("spotify") {
            session.sign_in("youtube", music::SignIn::Anonymous, cx);
        }
    });
}
