use std::ffi::c_void;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use gpui::{App, AppContext as _, Context, Entity, Global, Task};
use music::Track;
use tokio::sync::mpsc;

use crate::{Cover, Io, Playback, PlaybackState, Queue, Repeat, Sonora, join};

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod mpris;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
mod souvlaki;

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use self::souvlaki::Controls;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use mpris::Controls;

const BUS_NAME: &str = "hikari-music";
const DISPLAY_NAME: &str = "Hikari Music";
const SEEK_SLACK: Duration = Duration::from_secs(2);
const ARTWORK: &str = "artwork";

struct Attached {
    _remote: Entity<Remote>,
}

impl Global for Attached {}

enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Seek(Duration),
    Forward(Duration),
    Back(Duration),
    Volume(f64),
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    Shuffle(bool),
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    Repeat(Repeat),
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    Open(String),
}

pub fn attach(hwnd: Option<*mut c_void>, cx: &mut App) {
    if cx.has_global::<Attached>() {
        return;
    }
    let (sender, receiver) = mpsc::unbounded_channel();
    let controls = match Controls::new(hwnd, sender, cx) {
        Ok(controls) => controls,
        Err(error) => {
            return log::warn!("remote: cannot reach the system media controls: {error:#}");
        }
    };

    let sonora = Sonora::global(cx);
    let playback = sonora.playback.clone();
    let queue = sonora.queue.clone();
    let cover = sonora.cover.clone();
    let io = Io::global(cx);
    let remote = cx.new(|cx| Remote::new(controls, receiver, playback, queue, cover, io, cx));
    remote.update(cx, |remote, cx| remote.publish(cx));
    cx.set_global(Attached { _remote: remote });
}

pub struct Remote {
    controls: Controls,
    playback: Entity<Playback>,
    queue: Entity<Queue>,
    cover: Entity<Cover>,
    io: Io,
    shown: Option<String>,
    source: Option<String>,
    reported: Option<PlaybackState>,
    at: Duration,
    stamp: Instant,
    volume: Option<f32>,
    shuffle: Option<bool>,
    repeat: Option<Repeat>,
    artwork: Option<Task<()>>,
    _events: Task<()>,
}

impl Remote {
    fn new(
        controls: Controls,
        mut receiver: mpsc::UnboundedReceiver<Command>,
        playback: Entity<Playback>,
        queue: Entity<Queue>,
        cover: Entity<Cover>,
        io: Io,
        cx: &mut Context<Self>,
    ) -> Self {
        let _events = cx.spawn(async move |this, cx| {
            while let Some(command) = receiver.recv().await {
                if this.update(cx, |this, cx| this.act(command, cx)).is_err() {
                    break;
                }
            }
        });

        cx.observe(&playback, |this, _, cx| this.publish(cx))
            .detach();
        cx.observe(&queue, |this, _, cx| this.publish(cx)).detach();
        cx.observe(&cover, |this, _, cx| this.publish(cx)).detach();

        Self {
            controls,
            playback,
            queue,
            cover,
            io,
            shown: None,
            source: None,
            reported: None,
            at: Duration::ZERO,
            stamp: Instant::now(),
            volume: None,
            shuffle: None,
            repeat: None,
            artwork: None,
            _events,
        }
    }

    fn act(&mut self, command: Command, cx: &mut Context<Self>) {
        self.playback
            .clone()
            .update(cx, |playback, cx| match command {
                Command::Play => playback.resume(cx),
                Command::Pause => playback.pause(cx),
                Command::Toggle => playback.toggle_play(cx),
                Command::Next => playback.next(cx),
                Command::Previous => playback.previous(cx),
                Command::Seek(at) => playback.seek(at, cx),
                Command::Forward(step) => {
                    shift(playback, playback.position().saturating_add(step), cx)
                }
                Command::Back(step) => {
                    shift(playback, playback.position().saturating_sub(step), cx)
                }
                Command::Volume(level) => playback.set_volume(level as f32, cx),
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                Command::Repeat(repeat) => playback.set_repeat(repeat, cx),
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                Command::Shuffle(on) => {
                    self.queue.update(cx, |queue, cx| queue.set_shuffle(on, cx))
                }
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                Command::Open(id) => playback.play_origin(crate::Origin::radio(id), cx),
            });
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        let state = playback.state().clone();
        let at = playback.position();
        let track = playback.track().cloned();
        let volume = playback.volume();
        let repeat = playback.repeat();
        let shuffle = self.queue.read(cx).shuffle();

        if self.volume != Some(volume) {
            self.volume = Some(volume);
            self.controls.set_volume(volume.into());
        }
        if self.shuffle != Some(shuffle) {
            self.shuffle = Some(shuffle);
            self.controls.set_shuffle(shuffle);
        }
        if self.repeat != Some(repeat) {
            self.repeat = Some(repeat);
            self.controls.set_repeat(repeat);
        }

        let id = track.as_ref().and_then(|track| track.id.clone());
        let cover = track.as_ref().and_then(|track| self.artwork_url(track, cx));
        let moved = id != self.shown;
        if moved || cover != self.source {
            self.shown = id;
            self.source = cover.clone();
            self.artwork = None;
            let remote = cover.as_deref().is_some_and(is_remote);
            match (moved, remote) {
                (false, true) => {}
                _ => self
                    .controls
                    .describe(track.as_ref(), cover.as_deref().filter(|_| !remote)),
            }
            if let (Some(track), Some(url), true) = (track, cover, remote) {
                self.artwork = Some(self.fetch_artwork(track, url, cx));
            }
        }

        if self.reported.as_ref() == Some(&state) && self.at.as_secs() == at.as_secs() {
            return;
        }
        let expected = match self.reported {
            Some(PlaybackState::Playing) => self.at.saturating_add(self.stamp.elapsed()),
            _ => self.at,
        };
        let jumped = !moved && at.abs_diff(expected) > SEEK_SLACK;
        self.reported = Some(state.clone());
        self.at = at;
        self.stamp = Instant::now();

        self.controls.set_playback(&state, at);
        if jumped {
            self.controls.seeked(at);
        }
    }
}

impl Remote {
    fn artwork_url(&self, track: &Track, cx: &App) -> Option<String> {
        track
            .album_id
            .as_deref()
            .and_then(|album| self.cover.read(cx).large_for(album))
            .map(str::to_owned)
            .or_else(|| track.cover.clone())
    }

    fn fetch_artwork(&self, track: Track, url: String, cx: &mut Context<Self>) -> Task<()> {
        let io = self.io.clone();
        cx.spawn(async move |this, cx| {
            let fetched = join(io.spawn(async move { artwork(&url).await })).await;
            let path = match fetched {
                Ok(path) => path,
                Err(error) => return log::debug!("remote: cannot fetch the cover: {error:#}"),
            };
            this.update(cx, |this, _| {
                if this.shown == track.id {
                    let cover = format!("file://{}", path.display());
                    this.controls.describe(Some(&track), Some(&cover));
                }
            })
            .ok();
        })
    }
}

fn is_remote(cover: &str) -> bool {
    cover.starts_with("http://") || cover.starts_with("https://")
}

async fn artwork(url: &str) -> Result<PathBuf> {
    let dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music")
        .join(ARTWORK);
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    let key = format!("{:016x}", hasher.finish());
    for format in [
        image::ImageFormat::Jpeg,
        image::ImageFormat::Png,
        image::ImageFormat::WebP,
    ] {
        let candidate = dir.join(&key).with_extension(extension(format));
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    let bytes = reqwest::get(url)
        .await
        .context("cannot request the cover")?
        .error_for_status()
        .context("the cover request was refused")?
        .bytes()
        .await
        .context("cannot read the cover")?;
    let format = image::guess_format(&bytes).context("cannot tell the cover format")?;
    image::load_from_memory_with_format(&bytes, format).context("cannot decode the cover")?;

    std::fs::create_dir_all(&dir).context("cannot create the artwork cache")?;
    let path = dir.join(&key).with_extension(extension(format));
    std::fs::write(&path, &bytes).context("cannot store the cover")?;
    Ok(path)
}

fn extension(format: image::ImageFormat) -> &'static str {
    format.extensions_str().first().copied().unwrap_or("img")
}

fn shift(playback: &mut Playback, target: Duration, cx: &mut Context<Playback>) {
    let end = playback
        .track()
        .map(|track| track.duration)
        .unwrap_or(target);
    playback.seek(target.min(end), cx);
}

pub fn video_id(uri: &str) -> Option<String> {
    let (scheme, rest) = uri.trim().split_once("://")?;
    if !matches!(scheme, "https" | "http") {
        return None;
    }
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let id = match rest.split_once('/') {
        Some(("youtu.be", path)) => path.split(['?', '#', '/']).next()?,
        Some(("music.youtube.com" | "youtube.com" | "m.youtube.com", path)) => path
            .strip_prefix("watch?")?
            .split('&')
            .find_map(|pair| pair.strip_prefix("v="))?
            .split('#')
            .next()?,
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::video_id;

    #[test]
    fn reads_song_links() {
        let id = Some("dQw4w9WgXcQ".to_owned());
        assert_eq!(
            video_id("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD"),
            id
        );
        assert_eq!(
            video_id("https://www.youtube.com/watch?feature=x&v=dQw4w9WgXcQ"),
            id
        );
        assert_eq!(video_id("https://youtu.be/dQw4w9WgXcQ?si=abc"), id);
        assert_eq!(video_id("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(
            video_id("file://music.youtube.com/watch?v=dQw4w9WgXcQ"),
            None
        );
        assert_eq!(
            video_id("https://music.youtube.com@example.com/watch?v=dQw4w9WgXcQ"),
            None
        );
        assert_eq!(
            video_id("https://music.youtube.com/playlist?list=PL1"),
            None
        );
    }
}
