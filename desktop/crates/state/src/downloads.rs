use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Context as _, Result};
use gpui::{Context, Entity, EventEmitter};
use music::{LyricsProvider, LyricsQuery, MusicApi, Track};

use crate::{Io, Outcome, Session, Toasts, join};

/// How many finished downloads the queue page remembers. The files themselves stay on
/// disk; this is only the session's own feedback.
const RECENT: usize = 30;
const RETRY_DELAYS: [u64; 3] = [0, 1, 2];

/// What the vault hears about a finished download.
pub enum DownloadEvent {
    Finished { id: String, path: PathBuf },
}

impl EventEmitter<DownloadEvent> for Downloads {}

struct DownloadJob {
    track: Track,
    progress: Arc<AtomicU32>,
    client: Arc<dyn MusicApi>,
    batch: usize,
}

struct DownloadBatch {
    remaining: usize,
    failed: bool,
    single: bool,
}

/// Keeps streamed tracks as files under `~/Music/Hikari`, one background download per track
/// picked from a menu. A track that is already on disk or already downloading is skipped, so
/// picking it twice costs nothing. Completion is announced with a toast; the queue page
/// lists what is waiting, what is under way and what finished.
pub struct Downloads {
    session: Entity<Session>,
    downloading: HashMap<String, Arc<AtomicU32>>,
    queue: VecDeque<DownloadJob>,
    current: Option<Track>,
    batches: HashMap<usize, DownloadBatch>,
    next_batch: usize,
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
            downloading: HashMap::new(),
            queue: VecDeque::new(),
            current: None,
            batches: HashMap::new(),
            next_batch: 0,
            recent: Vec::new(),
            listing: Vec::new(),
        }
    }

    /// Whether `id` is being downloaded right now.
    pub fn is_downloading(&self, id: &str) -> bool {
        self.downloading.contains_key(id)
    }

    /// Updated directly by the transfer. A negative value means the size is too early to know.
    pub fn progress(&self, id: &str) -> Option<Arc<AtomicU32>> {
        self.downloading.get(id).cloned()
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

    pub fn is_queued(&self, id: &str) -> bool {
        self.queue.iter().any(|job| job.track.id.as_deref() == Some(id))
    }

    /// Direct track requests are moved to the front of the waiting queue.
    pub fn download(&mut self, tracks: Vec<Track>, priority: bool, cx: &mut Context<Self>) {
        let Some(client) = self.session.read(cx).client() else {
            Toasts::show(Outcome::Failed, "toast-download-failed-many", cx);
            return;
        };
        let batch = self.next_batch;
        self.next_batch += 1;
        let mut added = 0;
        for track in tracks {
            let Some(id) = track.id.as_deref().filter(|id| track.playable && !music::is_local_id(id)) else {
                continue;
            };
            if self.downloading.contains_key(id) {
                if priority && let Some(position) = self.queue.iter().position(|job| job.track.id.as_deref() == Some(id)) {
                    let job = self.queue.remove(position).expect("found queued download");
                    self.queue.push_front(job);
                    Toasts::about(Outcome::Done, "toast-download-prioritized", track.name, cx);
                }
                continue;
            }
            let progress = Arc::new(AtomicU32::new(0_f32.to_bits()));
            self.downloading.insert(id.to_owned(), progress.clone());
            let job = DownloadJob { track, progress, client: client.clone(), batch };
            if priority {
                Toasts::about(Outcome::Done, "toast-download-prioritized", job.track.name.clone(), cx);
                self.queue.push_front(job);
            } else {
                self.queue.push_back(job);
            }
            added += 1;
        }
        if added > 0 {
            self.batches.insert(batch, DownloadBatch { remaining: added, single: added == 1, failed: false });
        }
        self.advance(cx);
        self.relist();
        cx.notify();
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        if self.current.is_some() {
            return;
        }
        let Some(job) = self.queue.pop_front() else { return; };
        self.current = Some(job.track.clone());
        let io = Io::global(cx);
        let lyrics = self.lyrics.clone();
        cx.spawn(async move |this, cx| {
            let DownloadJob { track, progress, client, batch } = job;
            let fetching = track.clone();
            let result = join(io.spawn(async move { fetch(client, lyrics, &fetching, progress).await })).await;
            let _ = this.update(cx, |this, cx| this.settled(track, batch, result, cx));
        }).detach();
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
        self.listing = self.current.iter()
            .chain(self.queue.iter().map(|job| &job.track))
            .chain(&self.recent)
            .cloned()
            .collect();
    }

    fn settled(&mut self, track: Track, batch: usize, result: Result<PathBuf>, cx: &mut Context<Self>) {
        let id = track.id.clone().expect("queued tracks have IDs");
        self.downloading.remove(&id);
        self.current = None;
        match &result {
            Ok(path) => {
                self.remember(&track);
                cx.emit(DownloadEvent::Finished { id, path: path.clone() });
            }
            Err(error) => log::warn!("downloads: cannot keep {}: {error:#}", track.name),
        }
        if let Some(status) = self.batches.get_mut(&batch) {
            status.remaining -= 1;
            status.failed |= result.is_err();
            if status.remaining == 0 {
                let outcome = if status.failed { Outcome::Failed } else { Outcome::Done };
                if status.single {
                    let label = if status.failed { "toast-download-failed" } else { "toast-downloaded" };
                    Toasts::about(outcome, label, track.name, cx);
                } else {
                    let label = if status.failed { "toast-download-failed-many" } else { "toast-downloaded-many" };
                    Toasts::show(outcome, label, cx);
                }
                self.batches.remove(&batch);
            }
        }
        self.advance(cx);
        self.relist();
        cx.notify();
    }
}

/// Fetches `track` whole and files it with its `.lrc`, on the tokio runtime. The write and the
/// tagging run on a blocking thread, since lofty does synchronous file IO.
async fn fetch(
    client: Arc<dyn MusicApi>,
    lyrics: Vec<Arc<dyn LyricsProvider>>,
    track: &Track,
    progress: Arc<AtomicU32>,
) -> Result<PathBuf> {
    let id = track.id.as_deref().context("the track has no id")?;
    let (download, cover) = tokio::join!(download_audio(&*client, id, &progress), async {
        match track.cover.as_deref() {
            Some(url) => music::downloads::fetch_cover(url).await,
            None => None,
        }
    });
    let download = download?;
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

/// Re-resolves the source after transient resolver or transfer errors.
async fn download_audio(
    client: &dyn MusicApi,
    id: &str,
    progress: &AtomicU32,
) -> Result<music::downloads::Download> {
    let mut last = None;
    for delay in RETRY_DELAYS {
        if delay > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
        }
        progress.store((-1_f32).to_bits(), Ordering::Relaxed);
        match client
            .download_with_progress(id, &|received, total| {
                if let Some(total) = total.filter(|total| *total > 0) {
                    let fraction = (received as f32 / total as f32).clamp(0., 1.);
                    progress.store(fraction.to_bits(), Ordering::Relaxed);
                }
            })
            .await
        {
            Ok(download) => return Ok(download),
            Err(error) => last = Some(error),
        }
    }
    Err(last.context("no download attempt was made")?)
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
