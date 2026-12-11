
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use async_trait::async_trait;
use bytes::Bytes;
use ytmusic::{AudioStream, YtMusic};

use crate::audio::Trimmed;
use crate::engine::{self, Fetch, Loudness};
use crate::soundcloud::{SoundCloudClient, is_track_id};
use crate::stream::{PREROLL, Plain, Reader, Source, Stream};
use crate::trim::{self, Trim};
use crate::youtube::segments::Segments;
use crate::{PlaybackConfig, PlaybackEvents, PlaybackFactory, Player};

const PATIENCE: Duration = Duration::from_secs(15);
const ATTEMPTS: u32 = 2;
const REFERENCE_LUFS: f32 = -14.0;

#[derive(Clone)]
pub struct Loaded {
    stream: Stream,
    segments: Option<Arc<Segments>>,
    edit: Option<Trim>,
    loudness_db: Option<f32>,
    duration: Option<Duration>,
    hint: Option<&'static str>,
}

#[derive(Clone)]
pub struct Factory {
    api: Arc<YtMusic>,
    soundcloud: Arc<SoundCloudClient>,
}

impl Factory {
    pub fn new(api: Arc<YtMusic>, soundcloud: Arc<SoundCloudClient>) -> Self {
        Self { api, soundcloud }
    }
}

impl PlaybackFactory for Factory {
    fn start(&self, config: PlaybackConfig) -> (Box<dyn Player>, Box<dyn PlaybackEvents>) {
        engine::start(self.clone(), config)
    }
}

impl Source for AudioStream {
    async fn chunk(&mut self) -> Result<Option<Bytes>> {
        AudioStream::chunk(self).await
    }
}

#[async_trait]
impl Fetch for Factory {
    type Loaded = Loaded;
    type Source = Trimmed<rodio::Decoder<Reader>>;

    fn name(&self) -> &'static str {
        "yt"
    }

    async fn load(&self, id: &str) -> Result<Loaded> {
        if is_track_id(id) {
            let (stream, hint, duration) = self.soundcloud.start_stream(id).await?;
            return Ok(Loaded {
                stream,
                segments: None,
                edit: None,
                loudness_db: None,
                duration: Some(duration),
                hint: Some(hint),
            });
        }
        let mut attempt = 1;
        loop {
            match attempt_open(&self.api, id).await {
                Err(error) if attempt < ATTEMPTS && error.is::<tokio::time::error::Elapsed>() => {
                    log::warn!("playback: {id} stalled, trying again: {error:#}");
                    attempt += 1;
                }
                result => return result,
            }
        }
    }

    fn length(&self, loaded: &Loaded) -> Option<Duration> {
        loaded.duration
    }

    fn loudness(&self, loaded: &Loaded) -> Option<Loudness> {
        loaded.loudness_db.map(|db| Loudness {
            lufs: REFERENCE_LUFS + db,
            peak: None,
        })
    }

    fn gated(&self, error: &anyhow::Error) -> bool {
        error.downcast_ref::<ytmusic::SignInRequired>().is_some()
    }

    async fn downloaded(&self, loaded: &Loaded) {
        loaded.stream.finished().await;
    }

    fn reopen_to_seek(&self) -> bool {
        true
    }

    fn open(&self, id: &str, loaded: &Loaded, at: Duration) -> Option<Self::Source> {
        let priming = loaded.edit.map(|edit| edit.skip).unwrap_or_default();
        let entry = match at.is_zero() {
            true => None,
            false => loaded
                .segments
                .as_ref()
                .and_then(|segments| segments.entry(at + priming)),
        };
        let reader = match entry {
            Some(entry) => loaded.stream.spliced(entry.head, entry.graft),
            None => loaded.stream.reader(),
        };
        let builder = rodio::Decoder::builder()
            .with_data(reader)
            .with_seekable(false);
        let builder = match loaded.hint {
            Some(hint) => builder.with_hint(hint),
            None => builder,
        };
        let decoder = match builder.build() {
            Ok(decoder) => decoder,
            Err(error) => {
                log::warn!("playback: cannot decode track {id}: {error}");
                return None;
            }
        };
        let take = loaded.edit.and_then(|edit| edit.take);
        let (skip, take) = match entry {
            Some(entry) => (entry.into, None),
            None => (priming + at, take.map(|take| take.saturating_sub(at))),
        };
        Some(Trimmed::new(decoder, skip, take))
    }
}

async fn attempt_open(api: &Arc<YtMusic>, id: &str) -> Result<Loaded> {
    let started = Instant::now();
    let (format, audio) = tokio::time::timeout(PATIENCE, api.open_audio(id))
        .await
        .context("stream metadata timed out")??;
    let total = audio.total();
    let stream = tokio::time::timeout(PATIENCE, Stream::pulling(audio, total, Plain).primed())
        .await
        .context("stream preroll timed out")??;
    let (segments, edit) = stream
        .with(|_, spool| {
            let front = spool.bytes(0..spool.len().min(PREROLL)).unwrap_or_default();
            (Segments::read(&front), trim::from_mp4(&front))
        })
        .unwrap_or_default();
    log::debug!(
        "playback: {id} started, itag {} {} {} kbps, {:.1} MiB, {} segments, in {:?}",
        format.itag,
        format.codec,
        format.bitrate / 1000,
        total.unwrap_or_default() as f64 / (1024.0 * 1024.0),
        segments.as_ref().map_or(0, Segments::count),
        started.elapsed()
    );
    match edit {
        Some(edit) => log::debug!(
            "playback: {id} trims {:?} of priming, plays {:?}",
            edit.skip,
            edit.take
        ),
        None => log::debug!("playback: {id} carries no edit list"),
    }
    Ok(Loaded {
        stream,
        segments: segments.map(Arc::new),
        edit,
        loudness_db: format.loudness_db,
        duration: format.duration,
        hint: None,
    })
}
