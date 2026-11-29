use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui::{Context, Entity, Task};
use music::{MusicApi, Track};

use crate::{Io, Outcome, Session, Toasts, join};

/// How many finished downloads the queue page remembers. The files themselves stay on
/// disk; this is only the session's own feedback.
const RECENT: usize = 30;

/// Keeps streamed tracks as files under `~/Music/Sonora`, one background download per track
/// picked from a menu. A track that is already on disk or already downloading is skipped, so
/// picking it twice costs nothing. Completion is announced with a toast; the queue page
/// lists what is waiting, what is under way and what finished.
pub struct Downloads {
    session: Entity<Session>,
    downloading: HashSet<String>,
    queue: VecDeque<Track>,
    recent: Vec<Track>,
    listing: Vec<Track>,
    tasks: Vec<Task<()>>,
}

impl Downloads {
    pub fn new(session: Entity<Session>, _cx: &mut Context<Self>) -> Self {
        Self {
            session,
            downloading: HashSet::new(),
            queue: VecDeque::new(),
            recent: Vec::new(),
            listing: Vec::new(),
            tasks: Vec::new(),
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

    /// Whether `track` is already kept as a file.
    pub fn is_downloaded(&self, track: &Track) -> bool {
        music::downloads::existing_path(track).is_some()
    }

    /// What the queue page lists: the tracks still waiting or under way, then the ones
    /// finished this run.
    pub fn listing(&self) -> &[Track] {
        &self.listing
    }

    /// Downloads `tracks` one after another on the tokio runtime, skipping local tracks and
    /// whatever is already on disk or under way.
    pub fn download(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        let wanted: Vec<Track> = tracks
            .into_iter()
            .filter(|track| self.wanted(track))
            .collect();
        if wanted.is_empty() {
            return;
        }
        for track in &wanted {
            if let Some(id) = track.id.as_deref() {
                self.downloading.insert(id.to_owned());
            }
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
        self.tasks.push(cx.spawn(async move |this, cx| {
            let mut failed = 0;
            let first = wanted.first().map(|track| track.name.clone());
            for track in wanted {
                let result = join(io.spawn({
                    let client = client.clone();
                    let track = track.clone();
                    async move { fetch(client, &track).await }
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
                    if result.is_ok() {
                        this.remember(&track);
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
        }));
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

    /// Whether `track` still needs downloading: a playable streaming track that is neither
    /// on disk nor under way.
    fn wanted(&self, track: &Track) -> bool {
        let Some(id) = track.id.as_deref() else {
            return false;
        };
        track.playable
            && !music::is_local_id(id)
            && !self.downloading.contains(id)
            && music::downloads::existing_path(track).is_none()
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

/// Fetches `track` whole and files it, on the tokio runtime. The write and the tagging run
/// on a blocking thread, since lofty does synchronous file IO.
async fn fetch(client: Arc<dyn MusicApi>, track: &Track) -> Result<PathBuf> {
    let id = track.id.as_deref().context("the track has no id")?;
    if let Some(path) = music::downloads::existing_path(track) {
        return Ok(path);
    }
    let download = client.download(id).await?;
    let cover = match track.cover.as_deref() {
        Some(url) => music::downloads::fetch_cover(url).await,
        None => None,
    };
    let (track, cover) = (track.clone(), cover);
    tokio::task::spawn_blocking(move || {
        music::downloads::store(&track, &download, cover.as_deref())
    })
    .await
    .context("the download task panicked")?
}
