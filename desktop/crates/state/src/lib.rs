mod artist;
mod catalog;
mod connect;
mod cover;
mod detail;
mod discord;
mod downloads;
mod genre;
mod history;
mod home;
mod library;
mod logging;
mod lyrics;
mod mosaic;
mod network;
mod pins;
mod playback;
mod profile;
mod profiles;
mod queue;
mod remote;
mod scan;
mod scrobble;
mod search;
mod session;
mod settings;
mod sheets;
mod snapshot;
mod song;
mod tags;
mod toast;
mod together;
mod updates;
pub mod vault;
mod wake;
mod window_shape;

pub use artist::{ArtistDetail, ArtistDetailEvent};
pub use connect::{Connect, ConnectCommand, ConnectDevice, ConnectLink, RemoteState};
pub use cover::Cover;
pub use detail::{Collection, Detail, Header};
pub use downloads::{DownloadEvent, Downloads};
pub use genre::{GenreDetails, Genres};
pub use history::{History, HistoryState};
pub use home::Home;
pub use library::{
    Addition, Library, LibraryEvent, LibraryPart, LibraryState, Problem, Ready, Shelf,
};
pub use logging::log_file;
pub use lyrics::{Lyrics, LyricsState};
pub use network::{Network, Reconnected};
pub use pins::{PinSort, Pins};
pub use video::VideoFrames;
mod video;

pub use playback::{Origin, Playback, PlaybackState, Repeat, Sleep, Whence};
pub use profile::Profile;
pub use profiles::{ProfileEntry, Profiles};
pub use queue::{Named, Queue, Resume, Stub};
pub use remote::{Remote, attach as attach_remote, video_id as youtube_video_id};
pub use scan::Scan;
pub use scrobble::{ScrobbleRow, ScrobbleState, Scrobbling};
pub use search::{AlbumHit, ArtistHit, Hit, Kind, PlaylistHit, Search};
pub use session::{Failure, ProviderInfo, Session, SessionEvent, SessionState};
pub use settings::{
    AppSettings, DiscordName, FilterValue, FullscreenControlsAutohide, Reloaded,
    RomanizationScripts, SYSTEM_FONT, SideTab, remember_window, window_placement,
};
pub use song::SongDetail;
pub use tags::{TagState, Tags};
pub use toast::{Outcome, Target, Toast, Toasts};
pub use together::{Room as TogetherRoom, Together};
pub use updates::{Highlight, Release, UpdateState, Updates};
pub use vault::store::app_track;
pub use vault::Vault;
pub use wake::Wake;
pub use window_shape::{apply_window_rounding, install_rounded_window_hook};

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use gpui::{App, AppContext as _, Entity, Global};
use music::{LyricsProvider, MusicProvider};
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

#[derive(Clone)]
pub struct Io(Arc<Runtime>);

impl Global for Io {}

/// Worker threads for the tokio runtime. The work here is network calls and the json they
/// answer with, never a long computation, so the default of one worker per core buys nothing
/// and costs a stack and an allocator arena each.
const WORKERS: usize = 4;
/// The ceiling on blocking threads, which is where the sqlite reads, the artwork disk cache and
/// DNS lookups go. The artwork cache sits behind one lock, so threads past a handful only queue
/// on it while each holds a stack and an allocator arena. The default is 512.
const BLOCKING: usize = 8;
/// How long an idle blocking thread lingers before it exits. A burst of cover reads should not
/// leave its threads parked for the default ten seconds.
const LINGER: Duration = Duration::from_secs(2);

impl Io {
    pub fn new() -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(WORKERS)
            .max_blocking_threads(BLOCKING)
            .thread_keep_alive(LINGER)
            .thread_name("hikari-music-io")
            .enable_all()
            .build()?;

        Ok(Self(Arc::new(runtime)))
    }

    pub fn global(cx: &App) -> Self {
        cx.global::<Self>().clone()
    }

    pub fn handle(&self) -> tokio::runtime::Handle {
        self.0.handle().clone()
    }

    pub fn spawn<F>(&self, future: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.0.spawn(future)
    }

    pub fn spawn_blocking<F, R>(&self, func: F) -> JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        self.0.spawn_blocking(func)
    }
}

pub(crate) async fn join<T>(handle: JoinHandle<Result<T>>) -> Result<T> {
    handle.await?
}

/// Flattens a failed call's reason and tells `Network` about it, so one screen's failure puts
/// the whole app offline rather than only its own page.
pub(crate) fn blamed(error: &anyhow::Error, cx: &mut gpui::App) -> String {
    let reason = format!("{error:#}");
    Network::failed(&reason, cx);
    reason
}

/// Tells `Network` about a failure a caller only logs. An outage is then noticed at the first
/// call that runs into it, rather than the first one that happens to put its reason on a page.
pub(crate) fn noted(error: &anyhow::Error, cx: &mut gpui::App) {
    Network::failed(&format!("{error:#}"), cx);
}

/// Reports a network call's outcome to `Network` and turns its failure into the reason a screen
/// stores. A success is what puts the app back online the moment one load gets through.
pub(crate) fn settled<T>(result: Result<T>, cx: &mut gpui::App) -> std::result::Result<T, String> {
    match result {
        Ok(value) => {
            Network::reached(cx);
            Ok(value)
        }
        Err(error) => Err(blamed(&error, cx)),
    }
}

pub struct Sonora {
    pub session: Entity<Session>,
    pub cover: Entity<Cover>,
    pub downloads: Entity<Downloads>,
    pub library: Entity<Library>,
    pub history: Entity<History>,
    pub lyrics: Entity<Lyrics>,
    pub network: Entity<Network>,
    pub pins: Entity<Pins>,
    /// The local profiles; `profiles.read(cx).current_id()` is the current profile id.
    pub profiles: Entity<Profiles>,
    pub playback: Entity<Playback>,
    pub queue: Entity<Queue>,
    pub scan: Entity<Scan>,
    pub scrobbling: Entity<Scrobbling>,
    pub settings: Entity<AppSettings>,
    pub updates: Entity<Updates>,
    /// The per-profile library on disk: likes, own playlists, downloads, imports.
    pub vault: Entity<Vault>,
    pub wake: Entity<Wake>,
    /// The Listen Together room over the hub, if any.
    pub together: Entity<Together>,
    /// Hikari Connect: this profile's devices on the hub, and control of whichever one plays.
    pub connect: Entity<Connect>,
}

impl Global for Sonora {}

impl Sonora {
    pub fn global(cx: &App) -> &Self {
        cx.global()
    }
}

pub fn init(
    cx: &mut App,
    io: Io,
    database: storage::Database,
    providers: Vec<Arc<dyn MusicProvider>>,
    local_provider: Arc<dyn MusicProvider>,
    lyrics_providers: Vec<Arc<dyn LyricsProvider>>,
) {
    cx.set_global(io.clone());
    let settings = cx.new(|cx| {
        let mut settings = AppSettings::load(database.clone());
        settings.watch_files(cx);
        settings.report_broken(cx);
        settings
    });
    let session =
        cx.new(|cx| Session::new(providers, local_provider, settings.clone(), io.clone(), cx));
    let network = cx.new(|_| Network::new(session.clone(), io.clone()));
    // A run that started without a network never signed out, so the account it kept is tried
    // again the moment there is one.
    session.update(cx, |_, cx| {
        cx.subscribe(&network, |this, _, _: &Reconnected, cx| {
            this.restore_if_offline(cx)
        })
        .detach();
    });
    let queue = cx.new(|cx| Queue::new(session.clone(), settings.clone(), cx));
    let playback = cx.new(|cx| Playback::new(session.clone(), queue.clone(), settings.clone(), cx));
    let profiles = cx.new(|_| Profiles::standard());
    let downloads = cx.new(|cx| Downloads::new(session.clone(), lyrics_providers.clone(), database.clone(), cx));
    let vault = cx.new(|cx| {
        Vault::new(
            profiles.clone(),
            session.clone(),
            downloads.clone(),
            playback.clone(),
            io.clone(),
            cx,
        )
    });
    let cache = storage::Cache::standard();
    let library = cx.new(|cx| Library::new(session.clone(), vault.clone(), io.clone(), cache, cx));
    let history = cx.new(|cx| {
        History::new(
            session.clone(),
            playback.clone(),
            profiles.clone(),
            database.clone(),
            io.clone(),
            cx,
        )
    });
    let scan = cx.new(|cx| Scan::new(session.clone(), cx));
    let scrobbling = cx.new(|cx| {
        Scrobbling::new(
            playback.clone(),
            session.clone(),
            settings.clone(),
            io.clone(),
            cx,
        )
    });
    let lyrics = cx.new(|cx| {
        Lyrics::new(
            playback.clone(),
            queue.clone(),
            session.clone(),
            settings.clone(),
            lyrics_providers,
            io.clone(),
            cx,
        )
    });
    let cover = cx.new(|cx| Cover::new(session.clone(), playback.clone(), io.clone(), cx));
    let updates = cx.new(|cx| Updates::new(settings.clone(), io.clone(), cx));
    let pins = cx.new(|cx| Pins::new(settings.clone(), library.clone(), session.clone(), cx));
    debug_like(&playback, &library, cx);
    let wake = cx.new(|cx| Wake::new(settings.clone(), playback.clone(), io.clone(), cx));
    let together = cx.new(|cx| {
        Together::new(
            playback.clone(),
            queue.clone(),
            profiles.clone(),
            io.clone(),
            cx,
        )
    });
    let connect = cx.new(|cx| {
        Connect::new(
            playback.clone(),
            queue.clone(),
            vault.clone(),
            profiles.clone(),
            io.clone(),
            cx,
        )
    });
    discord::attach(
        playback.clone(),
        settings.clone(),
        session.clone(),
        cover.clone(),
        io,
        cx,
    );

    cx.set_global(Sonora {
        session,
        cover,
        downloads,
        library,
        history,
        lyrics,
        network,
        pins,
        profiles,
        playback,
        queue,
        scan,
        scrobbling,
        settings,
        updates,
        vault,
        wake,
        together,
        connect,
    });
}

/// `HIKARI_MUSIC_DEBUG_LIKE=like|unlike` likes or unlikes each track as it starts, through the
/// same `Library` path the heart button takes, so the like-to-download flow can be checked
/// without synthetic input. Does nothing without the variable.
fn debug_like(playback: &Entity<Playback>, library: &Entity<Library>, cx: &mut App) {
    let Ok(action) = std::env::var("HIKARI_MUSIC_DEBUG_LIKE") else {
        return;
    };
    let saved = action != "unlike";
    let library = library.clone();
    cx.subscribe(playback, move |playback, event, cx| {
        if let playback::PlaybackEvent::StartedPlayback = event
            && let Some(track) = playback.read(cx).track().cloned()
        {
            log::info!("debug: {action} {:?}", track.id);
            library.update(cx, |library, cx| {
                library.save_tracks(vec![track], saved, cx)
            });
        }
    })
    .detach();
}
