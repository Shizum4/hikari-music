use std::collections::{HashMap, HashSet, VecDeque};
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
const RETRY_DELAYS: [u64; 4] = [0, 1, 2, 4];
const DOWNLOAD_DEADLINE: std::time::Duration = std::time::Duration::from_secs(45);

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
    attempts: usize,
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
    cancel_current: Option<tokio::sync::oneshot::Sender<()>>,
    batches: HashMap<usize, DownloadBatch>,
    next_batch: usize,
    recent: Vec<Track>,
    failed: Vec<Track>,
    failures: HashMap<String, usize>,
    canceled: HashSet<String>,
    database: storage::Database,
    listing: Vec<Track>,
    lyrics: Vec<Arc<dyn LyricsProvider>>,
}

impl Downloads {
    pub fn new(
        session: Entity<Session>,
        lyrics: Vec<Arc<dyn LyricsProvider>>,
        database: storage::Database,
        _cx: &mut Context<Self>,
    ) -> Self {
        let failures = read_failures(&database).unwrap_or_else(|error| {
            log::warn!("downloads: cannot read failed attempts: {error:#}");
            HashMap::new()
        });
        let canceled = read_canceled(&database).unwrap_or_else(|error| {
            log::warn!("downloads: cannot read cancellations: {error:#}");
            HashSet::new()
        });
        Self {
            session,
            database,
            canceled,
            failures,
            failed: Vec::new(),
            lyrics,
            downloading: HashMap::new(),
            queue: VecDeque::new(),
            current: None,
            cancel_current: None,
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
        (self.current.as_ref()?.id.as_deref()? == id)
            .then(|| self.downloading.get(id).cloned())
            .flatten()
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
        self.queue
            .iter()
            .any(|job| job.track.id.as_deref() == Some(id))
    }

    pub fn is_blocked(&self, id: &str) -> bool {
        self.failures
            .get(id)
            .is_some_and(|count| *count >= RETRY_DELAYS.len())
    }

    /// Keeps failed and canceled jobs out of automatic startup recovery.
    pub fn can_resume(&self, id: &str) -> bool {
        !self.failures.contains_key(id) && !self.canceled.contains(id)
    }

    /// Restores failed rows from the vault without restarting their transfers.
    pub fn restore_failed(&mut self, tracks: &[Track], cx: &mut Context<Self>) {
        let mut changed = false;
        for track in tracks {
            if let Some(id) = track.id.as_deref()
                && self.failures.get(id).is_some_and(|count| *count > 0)
                && !self.canceled.contains(id)
                && !self.failed_in_queue(id)
                && !self.is_downloading(id)
            {
                self.failed.push(track.clone());
                changed = true;
            }
        }
        if changed {
            self.relist();
            cx.notify();
        }
    }

    pub fn failed_in_queue(&self, id: &str) -> bool {
        self.failed
            .iter()
            .any(|track| track.id.as_deref() == Some(id))
    }

    /// Cancels the selected transfers. Completed files and library membership are kept.
    pub fn cancel(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let mut retained = VecDeque::new();
        while let Some(job) = self.queue.pop_front() {
            if let Some(id) = job.track.id.as_ref().filter(|id| ids.contains(id)) {
                self.downloading.remove(id);
                self.set_canceled(id, true);
                self.finish_batch(job.batch, None, cx);
            } else {
                retained.push_back(job);
            }
        }
        self.queue = retained;
        if self
            .current
            .as_ref()
            .and_then(|track| track.id.as_ref())
            .is_some_and(|id| ids.contains(id))
            && let Some(cancel) = self.cancel_current.take()
        {
            let _ = cancel.send(());
        }
        for id in ids {
            if self.failed_in_queue(id) {
                self.set_canceled(id, true);
            }
        }
        self.failed
            .retain(|track| !track.id.as_ref().is_some_and(|id| ids.contains(id)));
        self.relist();
        cx.notify();
    }

    fn set_canceled(&mut self, id: &str, canceled: bool) {
        let changed = if canceled {
            self.canceled.insert(id.to_owned())
        } else {
            self.canceled.remove(id)
        };
        if changed {
            let sql = if canceled {
                "INSERT OR IGNORE INTO canceled_downloads VALUES (?)"
            } else {
                "DELETE FROM canceled_downloads WHERE track_id = ?"
            };
            if let Err(error) = self
                .database
                .open()
                .and_then(|db| Ok(db.execute(sql, [id])?))
            {
                log::warn!("downloads: cannot save cancellation: {error:#}");
            }
        }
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
            let Some(id) = track
                .id
                .as_deref()
                .filter(|id| track.playable && !music::is_local_id(id))
            else {
                continue;
            };
            if self.downloading.contains_key(id) {
                if priority
                    && let Some(position) = self
                        .queue
                        .iter()
                        .position(|job| job.track.id.as_deref() == Some(id))
                {
                    let mut job = self.queue.remove(position).expect("found queued download");
                    job.attempts = RETRY_DELAYS.len();
                    self.queue.push_front(job);
                    Toasts::about(Outcome::Done, "toast-download-prioritized", track.name, cx);
                }
                continue;
            }
            if !priority && self.is_blocked(id) {
                continue;
            }
            self.set_canceled(id, false);
            self.failed.retain(|track| track.id.as_deref() != Some(id));
            let progress = Arc::new(AtomicU32::new(0_f32.to_bits()));
            self.downloading.insert(id.to_owned(), progress.clone());
            let attempts = if priority {
                RETRY_DELAYS.len()
            } else {
                RETRY_DELAYS.len() - self.failures.get(id).copied().unwrap_or_default()
            };
            let job = DownloadJob {
                track,
                progress,
                client: client.clone(),
                batch,
                attempts,
            };
            if priority {
                self.queue.insert(added, job);
            } else {
                self.queue.push_back(job);
            }
            added += 1;
        }
        if added > 0 {
            self.batches.insert(
                batch,
                DownloadBatch {
                    remaining: added,
                    single: added == 1,
                    failed: false,
                },
            );
        }
        self.advance(cx);
        self.relist();
        cx.notify();
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        if self.current.is_some() {
            return;
        }
        let Some(job) = self.queue.pop_front() else {
            return;
        };
        self.current = Some(job.track.clone());
        let (cancel, canceled) = tokio::sync::oneshot::channel();
        self.cancel_current = Some(cancel);
        let io = Io::global(cx);
        let lyrics = self.lyrics.clone();
        cx.spawn(async move |this, cx| {
            let DownloadJob {
                track,
                progress,
                client,
                batch,
                attempts,
            } = job;
            let fetching = track.clone();
            let result = join(io.spawn(async move {
                fetch(client, lyrics, &fetching, progress, attempts, canceled).await
            }))
            .await;
            let _ = this.update(cx, |this, cx| this.settled(track, batch, result, cx));
        })
        .detach();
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
            .current
            .iter()
            .chain(&self.failed)
            .chain(self.queue.iter().map(|job| &job.track))
            .chain(&self.recent)
            .cloned()
            .collect();
    }

    pub fn has_failed(&self, id: &str) -> bool {
        self.is_blocked(id)
            || self
                .failed
                .iter()
                .any(|track| track.id.as_deref() == Some(id))
    }

    fn save_failures(&mut self, id: &str, attempts: usize) {
        let previous = self.failures.get(id).copied().unwrap_or_default();
        let count = if attempts == 0 {
            0
        } else {
            (previous + attempts).min(RETRY_DELAYS.len())
        };
        if previous == count {
            return;
        }
        if count == 0 {
            self.failures.remove(id);
        } else {
            self.failures.insert(id.to_owned(), count);
        }
        if let Err(error) = write_failures(&self.database, id, (count > 0).then_some(count)) {
            log::warn!("downloads: cannot save failed attempts: {error:#}");
        }
    }

    fn settled(
        &mut self,
        track: Track,
        batch: usize,
        result: Result<Option<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        let id = track.id.clone().expect("queued tracks have IDs");
        self.downloading.remove(&id);
        self.current = None;
        self.cancel_current = None;
        match &result {
            Ok(None) => self.set_canceled(&id, true),
            Ok(Some(path)) => {
                self.save_failures(&id, 0);
                self.remember(&track);
                cx.emit(DownloadEvent::Finished {
                    id,
                    path: path.clone(),
                });
            }
            Err(error) => {
                let attempts = error
                    .downcast_ref::<AudioAttemptsExhausted>()
                    .map_or(1, |failure| failure.attempts);
                self.save_failures(&id, attempts);
                self.failed
                    .retain(|failed| failed.id.as_deref() != Some(&id));
                self.failed.insert(0, track.clone());
                log::warn!("downloads: cannot keep {}: {error:#}", track.name);
            }
        }
        let outcome = match &result {
            Ok(None) => None,
            _ => Some((track.name.as_str(), result.is_err())),
        };
        self.finish_batch(batch, outcome, cx);
        self.advance(cx);
        self.relist();
        cx.notify();
    }

    fn finish_batch(&mut self, batch: usize, result: Option<(&str, bool)>, cx: &mut Context<Self>) {
        let Some(status) = self.batches.get_mut(&batch) else {
            return;
        };
        status.remaining -= 1;
        status.failed |= result.is_some_and(|(_, failed)| failed);
        if status.remaining != 0 {
            return;
        }
        let status = self.batches.remove(&batch).expect("finished batch");
        if let Some((name, _)) = result {
            let outcome = if status.failed {
                Outcome::Failed
            } else {
                Outcome::Done
            };
            if status.single {
                let label = if status.failed {
                    "toast-download-failed"
                } else {
                    "toast-downloaded"
                };
                Toasts::about(outcome, label, name.to_owned(), cx);
            } else {
                let label = if status.failed {
                    "toast-download-failed-many"
                } else {
                    "toast-downloaded-many"
                };
                Toasts::show(outcome, label, cx);
            }
        }
    }
}

fn read_canceled(database: &storage::Database) -> Result<HashSet<String>> {
    let db = database.open()?;
    let mut statement = db.prepare("SELECT track_id FROM canceled_downloads")?;
    Ok(statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn read_failures(database: &storage::Database) -> Result<HashMap<String, usize>> {
    let db = database.open()?;
    let mut statement = db.prepare("SELECT track_id, attempts FROM download_failures")?;
    Ok(statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn write_failures(database: &storage::Database, id: &str, count: Option<usize>) -> Result<()> {
    let db = database.open()?;
    if let Some(count) = count {
        db.execute(
            "INSERT OR REPLACE INTO download_failures VALUES (?, ?)",
            rusqlite::params![id, count],
        )?;
    } else {
        db.execute("DELETE FROM download_failures WHERE track_id = ?", [id])?;
    }
    Ok(())
}

#[derive(Debug)]
struct AudioAttemptsExhausted {
    attempts: usize,
    cause: anyhow::Error,
}

impl std::fmt::Display for AudioAttemptsExhausted {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{:#}", self.cause)
    }
}

impl std::error::Error for AudioAttemptsExhausted {}

/// Fetches `track` whole and files it with its `.lrc`, on the tokio runtime. The write and the
/// tagging run on a blocking thread, since lofty does synchronous file IO.
async fn fetch(
    client: Arc<dyn MusicApi>,
    lyrics: Vec<Arc<dyn LyricsProvider>>,
    track: &Track,
    progress: Arc<AtomicU32>,
    attempts: usize,
    canceled: tokio::sync::oneshot::Receiver<()>,
) -> Result<Option<PathBuf>> {
    let id = track.id.as_deref().context("the track has no id")?;
    let fetching = async {
        let cover = async {
            match track.cover.as_deref() {
                Some(url) => music::downloads::fetch_cover(url).await,
                None => None,
            }
        };
        let (audio, cover) = tokio::join!(download_audio(&*client, id, &progress, attempts), cover);
        Ok::<_, anyhow::Error>((audio?, cover))
    };
    let (download, cover) = tokio::select! {
        biased;
        _ = canceled => return Ok(None),
        result = fetching => result?,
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
    Ok(Some(path))
}

/// Re-resolves the source after transient resolver or transfer errors.
async fn download_audio(
    client: &dyn MusicApi,
    id: &str,
    progress: &AtomicU32,
    attempts: usize,
) -> Result<music::downloads::Download> {
    let deadline = tokio::time::Instant::now() + DOWNLOAD_DEADLINE;
    let mut last = None;
    for (index, delay) in RETRY_DELAYS.into_iter().take(attempts).enumerate() {
        if delay > 0 {
            let backoff = std::time::Duration::from_secs(delay);
            if tokio::time::Instant::now() + backoff >= deadline {
                break;
            }
            tokio::time::sleep(backoff).await;
        }
        progress.store((-1_f32).to_bits(), Ordering::Relaxed);
        let on_progress = |received, total: Option<u64>| {
            if let Some(total) = total.filter(|total| *total > 0) {
                let fraction = (received as f32 / total as f32).clamp(0., 1.);
                progress.store(fraction.to_bits(), Ordering::Relaxed);
            }
        };
        let result =
            tokio::time::timeout_at(deadline, client.download_with_progress(id, &on_progress))
                .await;
        let cause = match result {
            Ok(Ok(download)) => return Ok(download),
            Ok(Err(error)) => error,
            Err(error) => {
                return Err(AudioAttemptsExhausted {
                    attempts: index + 1,
                    cause: anyhow::Error::from(error)
                        .context("download did not complete within 45 seconds"),
                }
                .into());
            }
        };
        last = Some(AudioAttemptsExhausted {
            attempts: index + 1,
            cause,
        });
    }
    Err(last.context("no download attempt was made")?.into())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_attempts_survive_reopen_until_a_success_clears_them() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.sqlite");
        let database = storage::Database::at(path.clone());
        write_failures(&database, "track", Some(4)).unwrap();

        let reopened = storage::Database::at(path);
        assert_eq!(read_failures(&reopened).unwrap().get("track"), Some(&4));
        write_failures(&reopened, "track", None).unwrap();
        assert!(!read_failures(&database).unwrap().contains_key("track"));
    }
}
