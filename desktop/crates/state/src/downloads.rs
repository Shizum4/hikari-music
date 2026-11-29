use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui::{Context, Entity, EventEmitter};
use music::{LyricsProvider, LyricsQuery, MusicApi, Track};

use crate::{Io, Outcome, Session, Toasts, join};

/// How many finished downloads the queue page remembers. The files themselves stay on
/// disk; this is only the session's own feedback.
const RECENT: usize = 30;
static FETCH_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

/// What the vault hears about a finished download.
pub enum DownloadEvent {
    Finished { id: String, path: PathBuf },
}

impl EventEmitter<DownloadEvent> for Downloads {}

/// Keeps streamed tracks as files under `~/Music/Hikari`, one background download per track
/// picked from a menu. A track that is already on disk or already downloading is skipped, so
/// picking it twice costs nothing. Completion is announced with a toast; the queue page
/// lists what is waiting, what is under way and what finished.
pub struct Downloads {
    session: Entity<Session>,
    downloading: HashSet<String>,
    queue: VecDeque<Track>,
    recent: Vec<Track>,
    listing: Vec<Track>,
    lyrics: Vec<Arc<dyn LyricsProvider>>,
}

impl Downloads {
    pub fn new(
        session: Entity<Session>,
        lyrics: Vec<Arc<dyn LyricsProvider>>,
        _cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            lyrics,
            downloading: HashSet::new(),
            queue: VecDeque::new(),
            recent: Vec::new(),
            listing: Vec::new(),
        }
    }

    /// Whether `id` is being downloaded right now.
    pub fn is_downloading(&self, id: &str) -> bool {
        self.downloading.contains(id)
    }

    /// Whether anything is waiting or under way, which the player bar shows as a progress icon.
    pub fn active(&self) -> bool {
        !self.downloading.is_empty() || !self.queue.is_empty()
    }

    /// What the queue page lists: the tracks still waiting or under way, then the ones
    /// finished this run.
    pub fn listing(&self) -> &[Track] {
        &self.listing
    }

    /// Downloads `tracks` one after another on the tokio runtime, skipping local tracks and
    /// whatever is already on disk or under way.
    pub fn download(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        let mut wanted = Vec::new();
        for track in tracks {
            if track.playable
                && let Some(id) = track.id.as_ref().filter(|id| !music::is_local_id(id))
                && self.downloading.insert(id.clone())
            {
                wanted.push(track);
            }
        }
        if wanted.is_empty() {
            return;
        }
        self.queue.extend(wanted.iter().cloned());
        self.relist();
        cx.notify();
        let Some(client) = self.session.read(cx).client() else {
            for track in &wanted {
                self.settled(track.clone(), Err(anyhow::anyhow!("signed out")), cx);
            }
            return;
        };
        let single = wanted.len() == 1;
        let io = Io::global(cx);
        let lyrics = self.lyrics.clone();
        cx.spawn(async move |this, cx| {
            let mut failed = 0;
            let first = wanted.first().map(|track| track.name.clone());
            for track in wanted {
                let result = join(io.spawn({
                    let client = client.clone();
                    let track = track.clone();
                    let lyrics = lyrics.clone();
                    async move { fetch(client, lyrics, &track).await }
                }))
                .await;
                if result.is_err() {
                    failed += 1;
                    if let Err(error) = &result {
                        log::warn!("downloads: cannot keep {}: {error:#}", track.name);
                    }
                }
                this.update(cx, |this: &mut Self, cx| {
                    if let Some(id) = track.id.as_deref() {
                        this.downloading.remove(id);
                    }
                    this.dequeue(&track);
                    if let (Ok(path), Some(id)) = (&result, track.id.clone()) {
                        this.remember(&track);
                        cx.emit(DownloadEvent::Finished {
                            id,
                            path: path.clone(),
                        });
                    }
                    if single {
                        let name = first.clone().unwrap_or_default();
                        match &result {
                            Ok(_) => {
                                Toasts::about(Outcome::Done, "toast-downloaded", name.clone(), cx)
                            }
                            Err(_) => Toasts::about(
                                Outcome::Failed,
                                "toast-download-failed",
                                name.clone(),
                                cx,
                            ),
                        }
                    }
                    cx.notify();
                })
                .ok();
            }
            if !single {
                this.update(cx, |_, cx| match failed {
                    0 => Toasts::show(Outcome::Done, "toast-downloaded-many", cx),
                    _ => Toasts::show(Outcome::Failed, "toast-download-failed-many", cx),
                })
                .ok();
            }
        })
        .detach();
    }

    /// Drops a finished track from the queue, matching by id when it has one.
    fn dequeue(&mut self, track: &Track) {
        if let Some(id) = track.id.as_deref()
            && let Some(place) = self
                .queue
                .iter()
                .position(|queued| queued.id.as_deref() == Some(id))
        {
            self.queue.remove(place);
        } else {
            self.queue.pop_front();
        }
        self.relist();
    }

    /// Remembers a finished download for the queue page, newest first.
    fn remember(&mut self, track: &Track) {
        self.recent.retain(|kept| kept.id != track.id);
        self.recent.insert(0, track.clone());
        self.recent.truncate(RECENT);
        self.relist();
    }

    /// Rebuilds what the queue page lists after the queue or the recent runs change.
    fn relist(&mut self) {
        self.listing = self
            .queue
            .iter()
            .chain(self.recent.iter())
            .cloned()
            .collect();
    }

    fn settled(&mut self, track: Track, result: Result<PathBuf>, cx: &mut Context<Self>) {
        if let Some(id) = track.id.as_deref() {
            self.downloading.remove(id);
        }
        self.dequeue(&track);
        match result {
            Ok(_) => Toasts::about(Outcome::Done, "toast-downloaded", track.name.clone(), cx),
            Err(error) => {
                log::warn!("downloads: cannot keep {}: {error:#}", track.name);
                Toasts::about(
                    Outcome::Failed,
                    "toast-download-failed",
                    track.name.clone(),
                    cx,
                );
            }
        }
        cx.notify();
    }
}

/// Fetches `track` whole and files it with its `.lrc`, on the tokio runtime. The write and the
/// tagging run on a blocking thread, since lofty does synchronous file IO.
async fn fetch(
    client: Arc<dyn MusicApi>,
    lyrics: Vec<Arc<dyn LyricsProvider>>,
    track: &Track,
) -> Result<PathBuf> {
    let _slot = FETCH_SLOTS.acquire().await?;
    let id = track.id.as_deref().context("the track has no id")?;
    let download = client.download(id).await?;
    let cover = match track.cover.as_deref() {
        Some(url) => music::downloads::fetch_cover(url).await,
        None => None,
    };
    let tags = track.clone();
    let path = tokio::task::spawn_blocking(move || {
        music::downloads::store(&tags, &download, cover.as_deref())
    })
    .await
    .context("the download task panicked")??;
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        save_lyrics(lyrics, track, &path),
    )
    .await;
    Ok(path)
}

/// Writes the best lyrics the providers find next to `path`. Missing lyrics are not an error.
async fn save_lyrics(
    providers: Vec<Arc<dyn LyricsProvider>>,
    track: &Track,
    path: &std::path::Path,
) {
    let query = LyricsQuery {
        title: track.name.clone(),
        artist: track.artists.clone(),
        album: (!track.album.is_empty()).then(|| track.album.clone()),
        duration: track.duration,
        track: None,
    };
    let mut hits = Vec::new();
    for found in
        futures::future::join_all(providers.iter().map(|provider| provider.search(&query))).await
    {
        hits.extend(found.unwrap_or_default());
    }
    let Some(best) = music::lyrics::rank(&query, hits).into_iter().next() else {
        log::debug!("downloads: no lyrics for {}", track.name);
        return;
    };
    if let Err(error) = music::downloads::write_lrc(path, &best.lyrics) {
        log::warn!("downloads: {error:#}");
    }
}
