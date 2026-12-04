use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;

use crate::{PlaybackConfig, PlaybackEvent, PlaybackEvents, PlaybackFactory, Player, Spectrum};

pub(super) struct Factory(pub Arc<dyn PlaybackFactory>, pub Arc<dyn PlaybackFactory>);

impl PlaybackFactory for Factory {
    fn start(&self, config: PlaybackConfig) -> (Box<dyn Player>, Box<dyn PlaybackEvents>) {
        let (spotify, spotify_events) = self.0.start(config.clone());
        let (fallback, fallback_events) = self.1.start(config);
        let primary = Arc::new(AtomicBool::new(true));
        (
            Box::new(Playback {
                spotify,
                fallback,
                primary: primary.clone(),
            }),
            Box::new(Events {
                spotify: spotify_events,
                fallback: fallback_events,
                primary,
            }),
        )
    }
}

struct Playback {
    spotify: Box<dyn Player>,
    fallback: Box<dyn Player>,
    primary: Arc<AtomicBool>,
}

impl Playback {
    fn current(&self) -> &dyn Player {
        if self.primary.load(Ordering::Acquire) {
            self.spotify.as_ref()
        } else {
            self.fallback.as_ref()
        }
    }

    fn select(&self, id: &str) -> bool {
        let primary = super::is_track_id(id);
        if self.primary.load(Ordering::Acquire) == primary {
            return false;
        }
        self.current().pause();
        self.primary.store(primary, Ordering::Release);
        true
    }
}

impl Player for Playback {
    fn load(&self, id: &str, at: Duration, seamless: bool) -> Result<()> {
        let changed_source = self.select(id);
        self.current().load(id, at, seamless && !changed_source)
    }

    fn load_paused_at(&self, id: &str, at: Duration) -> Result<()> {
        self.select(id);
        self.current().load_paused_at(id, at)
    }

    fn preload(&self, id: &str, segue: bool) -> Result<()> {
        if super::is_track_id(id) == self.primary.load(Ordering::Acquire) {
            self.current().preload(id, segue)?;
        }
        Ok(())
    }

    fn play(&self) {
        self.current().play();
    }

    fn pause(&self) {
        self.current().pause();
    }

    fn seek(&self, position: Duration) {
        self.current().seek(position);
    }

    fn set_gain(&self, gain: f32) {
        self.spotify.set_gain(gain);
        self.fallback.set_gain(gain);
    }

    fn spectrum(&self) -> Option<Spectrum> {
        self.current().spectrum()
    }
}

struct Events {
    spotify: Box<dyn PlaybackEvents>,
    fallback: Box<dyn PlaybackEvents>,
    primary: Arc<AtomicBool>,
}

#[async_trait]
impl PlaybackEvents for Events {
    async fn next(&mut self) -> Option<PlaybackEvent> {
        loop {
            let (primary, event) = tokio::select! {
                event = self.spotify.next() => (true, event?),
                event = self.fallback.next() => (false, event?),
            };
            if primary == self.primary.load(Ordering::Acquire) {
                return Some(event);
            }
        }
    }
}
