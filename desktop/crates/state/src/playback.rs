use std::collections::HashSet;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use gpui::{App, Context, Entity, EventEmitter, SharedString, Task};
use music::equalizer::{Equalizer, Gains};
use music::{
    Blend, MusicApi, PlaybackConfig, PlaybackEvent as BackendEvent, PlaybackEvents,
    PlaybackFactory, Player, Spectrum, Track,
};
use ui::{Pin, PinKind};

type Fetch = std::pin::Pin<Box<dyn Future<Output = Result<Vec<Track>>> + Send>>;
type Gathered =
    std::pin::Pin<Box<dyn Future<Output = Result<(Vec<Track>, Option<String>)>> + Send>>;

#[derive(Clone, Copy, PartialEq)]
enum Refusal {
    Keys,
    SignIn,
}

#[derive(Clone, Copy, PartialEq)]
enum Start {
    Pick,
    Skip,
    Burst,
    Segue,
    Retry,
}

impl Start {
    fn debounce(self) -> Duration {
        match self {
            Self::Burst => SKIP_DEBOUNCE,
            Self::Pick | Self::Skip | Self::Segue | Self::Retry => Duration::ZERO,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Play,
    Pause,
}

#[derive(Clone, Copy)]
enum QueuePlacement {
    Next,
    End,
    Last,
    Gap(usize),
}

impl QueuePlacement {
    fn toast(self, source: &str) -> Option<String> {
        match self {
            Self::Next => Some(format!("toast-next-{source}")),
            Self::End => Some(format!("toast-queued-{source}")),
            Self::Last => Some(format!("toast-last-{source}")),
            Self::Gap(_) => None,
        }
    }
}

use crate::queue::Queue;
use serde::{Deserialize, Serialize};

use crate::{AppSettings, Io, Network, Outcome, Session, SessionEvent, Target, Toasts, join};

const POSITION_INTERVAL: Duration = Duration::from_millis(500);
const CLOCK_SETTLE: Duration = Duration::from_secs(1);
const STALE_POSITIONS: u8 = 2;
const SEEK_SNAP: Duration = Duration::from_millis(100);
const PRELOAD_BEFORE_END: Duration = Duration::from_secs(10);
const SKIP_DEBOUNCE: Duration = Duration::from_millis(250);
const RESTART_WINDOW: Duration = Duration::from_secs(3);
const KEY_COOLDOWN: Duration = Duration::from_secs(1);
const FAILURE_LIMIT: u8 = 3;
const THROTTLE_WAIT: Duration = Duration::from_secs(2);
const THROTTLE_CAP: Duration = Duration::from_secs(30);
const THROTTLE_LIMIT: u8 = 6;
const RESUME_STEP: Duration = Duration::from_secs(5);
const STALE_PAUSE: Duration = Duration::from_secs(5 * 60);
const TAPER_DB: f32 = 50.;
const SIMILAR_LIMIT: usize = 20;

const RADIO_LOOKAHEAD: usize = 10;

const STATION_DRY_LIMIT: u8 = 3;

struct Preloaded {
    id: String,
    segue: bool,
}

struct LiveClock {
    base: Duration,
    since: Option<Instant>,
    correction: f64,
    settle: f64,
}

impl LiveClock {
    fn new() -> Self {
        Self {
            base: Duration::ZERO,
            since: None,
            correction: 0.,
            settle: CLOCK_SETTLE.as_secs_f64(),
        }
    }

    fn reset(&mut self, at: Duration, running: bool) {
        self.base = at;
        self.since = running.then(Instant::now);
        self.correction = 0.;
        self.settle = CLOCK_SETTLE.as_secs_f64();
    }

    fn correct(&mut self, toward: Duration) {
        self.correct_at(toward, Instant::now());
    }

    fn correct_at(&mut self, toward: Duration, now: Instant) {
        let shown = self.at(now);
        self.base = shown;
        self.since = Some(now);
        self.correction = signed_gap(toward, shown);
        self.settle = CLOCK_SETTLE.as_secs_f64() + self.correction.abs();
    }

    fn now(&self) -> Duration {
        self.at(Instant::now())
    }

    fn at(&self, now: Instant) -> Duration {
        let Some(since) = self.since else {
            return self.base;
        };
        let elapsed = now.saturating_duration_since(since).as_secs_f64();
        let blend = (elapsed / self.settle).clamp(0., 1.);
        shifted(self.base, elapsed + self.correction * blend)
    }
}

fn signed_gap(to: Duration, from: Duration) -> f64 {
    match to >= from {
        true => (to - from).as_secs_f64(),
        false => -(from - to).as_secs_f64(),
    }
}

fn shifted(base: Duration, seconds: f64) -> Duration {
    match seconds >= 0. {
        true => base.saturating_add(Duration::from_secs_f64(seconds)),
        false => base.saturating_sub(Duration::from_secs_f64(-seconds)),
    }
}

fn gain(level: f32) -> f32 {
    match level.clamp(0., 1.) {
        level if level <= 0. => 0.,
        level => 10f32.powf(TAPER_DB * (level - 1.) / 20.),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Idle,
    Playing,
    Paused,
    Loading,
    Failed(String),
}

pub enum PlaybackEvent {
    StartedPlayback,
    EndedPlayback,
    Paused,
    Seeked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sleep {
    After(Duration),
    EndOfTrack,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Whence {
    Album,
    Playlist,
    Artist,
    Radio,
    Saved,
    Local,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Origin {
    pub whence: Whence,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<SharedString>,
}

impl PartialEq for Origin {
    fn eq(&self, other: &Self) -> bool {
        self.whence == other.whence && self.id == other.id
    }
}

impl Eq for Origin {}

impl Origin {
    pub fn album(id: impl Into<String>) -> Self {
        Self::of(Whence::Album, id)
    }

    pub fn playlist(id: impl Into<String>) -> Self {
        Self::of(Whence::Playlist, id)
    }

    pub fn artist(id: impl Into<String>) -> Self {
        Self::of(Whence::Artist, id)
    }

    pub fn radio(id: impl Into<String>) -> Self {
        Self::of(Whence::Radio, id)
    }

    pub fn saved() -> Self {
        Self::of(Whence::Saved, String::new())
    }

    pub fn local() -> Self {
        Self::of(Whence::Local, String::new())
    }

    pub fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    fn of(whence: Whence, id: impl Into<String>) -> Self {
        Self {
            whence,
            id: id.into(),
            name: None,
        }
    }
}

impl From<&Pin> for Origin {
    fn from(pin: &Pin) -> Self {
        let origin = match pin.kind {
            PinKind::Album => Origin::album(pin.id.clone()),
            PinKind::Playlist => Origin::playlist(pin.id.clone()),
            PinKind::Artist => Origin::artist(pin.id.clone()),
            PinKind::Song => Origin::radio(pin.id.clone()),
        };
        origin.named(pin.title.clone())
    }
}

#[derive(Clone, PartialEq)]
struct Station {
    origin: Origin,
    next: String,
}

pub struct Playback {
    pub(crate) connect_queue_route: Option<crate::connect::QueueRoute>,
    state: PlaybackState,
    position: Duration,
    clock: LiveClock,
    track: Option<Track>,
    source_id: Option<String>,
    engine: Option<Box<dyn Player>>,
    local_engine: Option<Box<dyn Player>>,
    session: Entity<Session>,
    queue: Entity<Queue>,
    settings: Entity<AppSettings>,
    level: f32,
    normalisation: bool,
    gapless: bool,
    equalizer: Equalizer,
    blend: Blend,
    repeat: Repeat,
    radio: bool,
    seeded: Option<String>,
    station: Option<Station>,
    topping: Option<Task<()>>,
    dry: u8,
    task: Option<Task<()>>,
    local_task: Option<Task<()>>,
    load: Option<Task<()>>,
    fetch: Option<Task<()>>,
    enqueue: Option<Task<()>>,
    suggest: Option<Task<()>>,
    preloaded: Option<Preloaded>,
    skipped: Option<Instant>,
    blocked_until: Option<Instant>,
    failures: u8,
    throttles: u8,
    paused_at: Option<SystemTime>,
    refused: Option<Refusal>,
    resume_at: Option<Duration>,
    seek_in_flight: Option<Duration>,
    seek_next: Option<Duration>,
    stale_positions: u8,
    seek_target: Option<Duration>,
    intent: Intent,
    resume_ready: bool,
    awaiting_reconnect: bool,
    stored: Duration,
    sleep: Option<Sleep>,
    sleep_task: Option<Task<()>>,
    open: Option<Task<()>>,
}

fn own_playlist_tracks(id: &str, cx: &mut App) -> Option<Vec<Track>> {
    let vault = crate::Sonora::global(cx).vault.clone();
    vault.update(cx, |vault, cx| vault.playlist_tracks(id, cx))
}

fn disk_album_tracks(id: &str, cx: &App) -> Option<Vec<Track>> {
    if !music::is_local_id(id) && !Network::lost(cx) {
        return None;
    }
    Some(
        crate::Sonora::global(cx)
            .library
            .read(cx)
            .disk_album(id)?
            .tracks,
    )
}

fn disk_artist_tracks(id: &str, cx: &App) -> Option<Vec<Track>> {
    if !music::is_local_id(id) && !Network::lost(cx) {
        return None;
    }
    Some(
        crate::Sonora::global(cx)
            .library
            .read(cx)
            .disk_artist(id)?
            .top_tracks,
    )
}

impl EventEmitter<PlaybackEvent> for Playback {}

impl Playback {
    pub fn new(
        session: Entity<Session>,
        queue: Entity<Queue>,
        settings: Entity<AppSettings>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&session, |this, session, event, cx| match event {
            SessionEvent::SignedIn => {
                let Some(playback) = session.read(cx).playback() else {
                    return;
                };
                this.start_engine(playback, cx);
                this.adopt(cx);
            }
            SessionEvent::Reconnected => {
                let Some(playback) = session.read(cx).playback() else {
                    return;
                };
                this.rebind(playback, cx);
            }
            SessionEvent::SignedOut => this.teardown(cx),
            SessionEvent::LocalChanged => {
                if this.local_engine.is_none()
                    && let Some(playback) = session.read(cx).local_playback()
                {
                    this.start_local_engine(playback, cx);
                }
            }
        })
        .detach();
        cx.observe(&queue, |this, _, cx| {
            this.continue_station(cx);
            this.suggest_similar(cx);
        })
        .detach();

        let level = settings.read(cx).volume();
        let normalisation = settings.read(cx).normalisation();
        let gapless = settings.read(cx).gapless();
        let equalizer = Equalizer::new(
            settings.read(cx).equalizer(),
            &settings.read(cx).equalizer_gains(),
        );
        let blend = Blend::new(
            settings.read(cx).crossfade(),
            settings.read(cx).skip_silence(),
        );
        let repeat = settings.read(cx).repeat();
        let radio = settings.read(cx).radio();

        let mut playback = Self {
            connect_queue_route: None,
            state: PlaybackState::Idle,
            position: Duration::ZERO,
            clock: LiveClock::new(),
            track: None,
            source_id: None,
            engine: None,
            local_engine: None,
            session,
            queue,
            settings,
            level,
            normalisation,
            gapless,
            equalizer,
            blend,
            repeat,
            radio,
            seeded: None,
            station: None,
            topping: None,
            dry: 0,
            task: None,
            local_task: None,
            load: None,
            fetch: None,
            enqueue: None,
            suggest: None,
            preloaded: None,
            skipped: None,
            blocked_until: None,
            failures: 0,
            throttles: 0,
            paused_at: None,
            refused: None,
            resume_at: None,
            seek_in_flight: None,
            seek_next: None,
            stale_positions: 0,
            seek_target: None,
            intent: Intent::Pause,
            resume_ready: false,
            awaiting_reconnect: false,
            stored: Duration::ZERO,
            sleep: None,
            sleep_task: None,
            open: None,
        };
        if let Some(factory) = playback.session.read(cx).local_playback() {
            playback.start_local_engine(factory, cx);
        }
        playback
    }

    pub fn play(&mut self, track: &Track, cx: &mut Context<Self>) {
        if !self.connect_queue_route.as_ref().is_some_and(|route| route.start(std::slice::from_ref(track), 0)) {
            self.play_remote(track, cx);
        }
    }

    pub(crate) fn play_remote(&mut self, track: &Track, cx: &mut Context<Self>) {
        self.load_after(track, Start::Pick, cx);
    }

    fn route_connect_queue(&self, tracks: &[Track], next: bool) -> bool {
        self.connect_queue_route
            .as_ref()
            .is_some_and(|route| route.enqueue(tracks, next))
    }

    pub(crate) fn discard_queue(&mut self, cx: &mut Context<Self>) {
        self.pause(cx);
        self.load = None;
        self.fetch = None;
        self.leave_station();
        self.track = None;
        self.source_id = None;
        self.state = PlaybackState::Idle;
        self.position = Duration::ZERO;
        self.clock.reset(Duration::ZERO, false);
        self.queue.update(cx, Queue::clear);
        self.remember(true, cx);
        cx.notify();
    }

    fn engine_for(&self, id: &str) -> Option<&dyn Player> {
        match music::is_local_id(id) {
            true => self.local_engine.as_deref(),
            false => self.engine.as_deref(),
        }
    }

    fn active_engine(&self) -> Option<&dyn Player> {
        self.track.as_ref()?;
        self.engine_for(self.source_id.as_deref()?)
    }

    pub fn spectrum(&self, cx: &App) -> Option<Spectrum> {
        let spectrum = self.active_engine()?.spectrum()?;
        spectrum.set_absolute(self.settings.read(cx).visualizer_absolute());
        Some(spectrum)
    }

    fn silence_other(&self, id: &str) {
        let other = match music::is_local_id(id) {
            true => self.engine.as_deref(),
            false => self.local_engine.as_deref(),
        };
        if let Some(engine) = other {
            engine.pause();
        }
    }

    fn spotify_match_needed(&self, id: &str, cx: &App) -> bool {
        self.session.read(cx).provider_slug() == Some("spotify")
            && !music::is_local_id(id)
            && !music::spotify::is_track_id(id)
    }

    pub fn preload(&mut self, track: &Track, cx: &App) {
        self.preload_internal(track, false, cx);
    }

    fn preload_internal(&mut self, track: &Track, segue: bool, cx: &App) {
        let Some(id) = track.id.as_deref() else {
            return;
        };
        let source = crate::vault::downloaded_source(id, cx);
        let resolved = source.as_deref().unwrap_or(id);
        if self.spotify_match_needed(resolved, cx)
            || (!track.playable && source.is_none())
            || self.source_id.as_deref() == Some(resolved)
            || (segue && music::is_local_id(resolved) != self.local_active())
        {
            return;
        }
        if self
            .preloaded
            .as_ref()
            .is_some_and(|held| held.id == resolved && (held.segue || !segue))
        {
            return;
        }
        let Some(engine) = self.engine_for(resolved) else {
            return;
        };
        match engine.preload(resolved, segue) {
            Ok(()) => {
                self.preloaded = Some(Preloaded {
                    id: resolved.to_owned(),
                    segue,
                })
            }
            Err(error) => {
                self.preloaded = None;
                log::warn!("playback: cannot preload {}: {error:#}", track.name);
            }
        }
    }

    fn load_after(&mut self, track: &Track, start: Start, cx: &mut Context<Self>) {
        self.load_from(track, Duration::ZERO, start, cx);
    }

    fn load_from(&mut self, track: &Track, at: Duration, start: Start, cx: &mut Context<Self>) {
        let Some(id) = track.id.clone() else {
            return self.failed(format!("{} has no track id", track.name), cx);
        };
        let source = crate::vault::downloaded_source(&id, cx);
        let downloaded = source.is_some();
        let id = source.unwrap_or(id);
        let is_local = music::is_local_id(&id);
        if !is_local {
            match self.refused {
                Some(Refusal::Keys) => return self.refuse(cx),
                Some(Refusal::SignIn) => return self.gate(cx),
                None => {}
            }
        }
        if !track.playable && !downloaded {
            return self.failed(format!("{} is not available to stream", track.name), cx);
        }
        if !is_local && Network::lost(cx) {
            return self.unreachable(start, cx);
        }
        if self.engine_for(&id).is_none() {
            return;
        }
        let previous_local = self.source_id.as_deref().is_some_and(music::is_local_id);
        let segue = start == Start::Segue && previous_local == is_local;
        self.silence_other(&id);
        if !matches!(start, Start::Segue | Start::Retry) {
            self.failures = 0;
        }
        if start == Start::Pick {
            self.throttles = 0;
        }

        let match_track = self.spotify_match_needed(&id, cx)
            .then(|| self.session.read(cx).client())
            .flatten()
            .map(|client| (client, track.clone()));
        if match_track.is_some() && let Some(engine) = self.active_engine() {
            engine.pause();
        }

        self.track = Some(track.clone());
        self.source_id = Some(id.clone());
        self.state = PlaybackState::Loading;
        self.position = at;
        self.clock.reset(at, false);
        self.preloaded = None;
        self.resume_at = None;
        self.seek_in_flight = None;
        self.seek_next = None;
        self.seek_target = None;
        self.intent = Intent::Play;
        self.resume_ready = false;
        cx.notify();

        let wait = self
            .blocked_until
            .and_then(|until| until.checked_duration_since(Instant::now()))
            .unwrap_or_default()
            .max(start.debounce());

        let io = crate::Io::global(cx);
        self.load = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let preferred = if let Some((client, track)) = match_track {
                io.spawn(async move {
                    tokio::time::timeout(Duration::from_secs(8), client.preferred_track(&track)).await?
                }).await.map_err(anyhow::Error::from).and_then(|result| result)
            } else {
                Ok(None)
            };
            this.update(cx, |this, cx| {
                if this.intent == Intent::Pause {
                    return this.hold(at, cx);
                }
                let id = match preferred {
                    Ok(track) => track.and_then(|track| track.id).unwrap_or(id),
                    Err(error) => {
                        let reason = crate::blamed(&error, cx);
                        return this.failed(reason, cx);
                    }
                };
                this.source_id = Some(id.clone());
                let Some(engine) = this.engine_for(&id) else {
                    return;
                };
                if let Err(error) = engine.load(&id, at, segue) {
                    let reason = crate::blamed(&error, cx);
                    this.failed(reason, cx);
                }
            })
            .ok();
        }));
    }

    pub fn start(
        &mut self,
        tracks: Vec<Track>,
        index: usize,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        if self.connect_queue_route.as_ref().is_some_and(|route| route.start(&tracks, index))
        {
            return;
        }
        self.fetch = None;
        self.begin(tracks, index, origin, cx);
    }

    pub(crate) fn start_transferred(
        &mut self,
        tracks: Vec<Track>,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.fetch = None;
        let Some(track) = self
            .queue
            .update(cx, |queue, cx| queue.start_in_order(tracks, index, cx))
        else {
            return;
        };
        self.leave_station();
        self.play_remote(&track, cx);
    }

    pub fn start_any(
        &mut self,
        tracks: Vec<Track>,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        self.prepare_collection_play(origin.as_ref(), cx);
        let index = self.opener(&tracks, cx).unwrap_or_default();
        self.start(tracks, index, origin, cx);
    }

    pub fn shuffle_any(
        &mut self,
        tracks: Vec<Track>,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        self.queue
            .update(cx, |queue, cx| queue.set_shuffle(true, cx));
        let index = self.opener(&tracks, cx).unwrap_or_default();
        self.start(tracks, index, origin, cx);
    }

    fn prepare_collection_play(&self, origin: Option<&Origin>, cx: &mut Context<Self>) {
        if origin.is_some_and(|origin| origin.whence == Whence::Playlist) {
            self.queue.update(cx, |queue, cx| queue.set_shuffle(false, cx));
        }
    }

    fn opener(&self, tracks: &[Track], cx: &Context<Self>) -> Option<usize> {
        let playable = tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track.playable)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        match self.queue.read(cx).shuffle() {
            true => fastrand::choice(&playable).copied(),
            false => playable.first().copied(),
        }
    }

    pub fn play_radio(&mut self, seed: &Track, cx: &mut Context<Self>) {
        if self.connect_queue_route.as_ref().is_some_and(|route| route.start(std::slice::from_ref(seed), 0)) {
            return;
        }
        let Some(id) = seed.id.clone() else {
            return self.failed(format!("{} has no track id", seed.name), cx);
        };
        if !seed.playable {
            return self.failed(format!("{} is not available to stream", seed.name), cx);
        }

        let origin = Origin::radio(id.clone()).named(seed.name.clone());
        let Some(client) = self.client_for(&id, cx) else {
            return;
        };

        self.fetch = None;
        self.begin(vec![seed.clone()], 0, Some(origin.clone()), cx);

        let seed_id = seed.id.clone();
        let io = Io::global(cx);
        self.fetch = Some(cx.spawn(async move |this, cx| {
            let loaded = join(io.spawn(async move {
                let (mut tracks, next) = client.track_radio(&id, None).await?;
                tracks.retain(|track| track.id != seed_id && track.playable);
                Ok((tracks, next))
            }))
            .await;

            this.update(cx, |this, cx| match loaded {
                Ok((tracks, next)) if this.origin(cx) == Some(&origin) => {
                    this.station = next.map(|next| Station {
                        origin: origin.clone(),
                        next,
                    });
                    this.queue
                        .update(cx, |queue, cx| queue.extend_context(tracks, origin, cx));
                }
                Ok(_) => {}
                Err(error) => {
                    log::error!("playback: cannot load radio queue: {error:#}");
                    crate::noted(&error, cx);
                }
            })
            .ok();
        }));
    }

    fn play_radio_of(&mut self, origin: Origin, cx: &mut Context<Self>) {
        let id = origin.id.clone();
        self.gather(origin, cx, move |client| {
            Box::pin(async move {
                let (mut tracks, next) = client.track_radio(&id, None).await?;
                tracks.retain(|track| track.playable);
                Ok((tracks, next))
            })
        });
    }

    pub fn enqueue(&mut self, track: Track, cx: &mut Context<Self>) {
        if self.route_connect_queue(std::slice::from_ref(&track), false) {
            return;
        }
        if self.queue.read(cx).current().is_none() {
            self.begin(vec![track], 0, None, cx);
            return;
        }
        let name = track.name.clone();
        let target = song_target(&track);
        self.queue.update(cx, |queue, cx| queue.append(track, cx));
        Toasts::linked(Outcome::Done, "toast-queued-track", name, target, cx);
    }

    pub fn play_next(&mut self, track: Track, cx: &mut Context<Self>) {
        if self.route_connect_queue(std::slice::from_ref(&track), true) {
            return;
        }
        if self.queue.read(cx).current().is_none() {
            self.begin(vec![track], 0, None, cx);
            return;
        }
        let name = track.name.clone();
        let target = song_target(&track);
        self.queue.update(cx, |queue, cx| queue.prepend(track, cx));
        Toasts::linked(Outcome::Done, "toast-next-track", name, target, cx);
    }

    pub fn enqueue_all(
        &mut self,
        tracks: Vec<Track>,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        if !self.route_connect_queue(&tracks, false) {
            self.enqueue_local(tracks, origin, false, cx);
        }
    }

    pub fn play_next_all(
        &mut self,
        tracks: Vec<Track>,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        if !self.route_connect_queue(&tracks, true) {
            self.enqueue_local(tracks, origin, true, cx);
        }
    }

    pub(crate) fn receive_shared_tracks(
        &mut self,
        tracks: Vec<Track>,
        next: bool,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_local(tracks, None, next, cx);
    }

    fn enqueue_local(
        &mut self,
        tracks: Vec<Track>,
        origin: Option<Origin>,
        next: bool,
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        if self.queue.read(cx).current().is_none() {
            self.begin(tracks, 0, origin, cx);
        } else if next {
            self.queue
                .update(cx, |queue, cx| queue.prepend_all(tracks, origin, cx));
        } else {
            self.queue
                .update(cx, |queue, cx| queue.append_all(tracks, origin, cx));
        }
    }

    pub fn play_last(&mut self, track: Track, cx: &mut Context<Self>) {
        if self.queue.read(cx).current().is_none() {
            self.begin(vec![track], 0, None, cx);
            return;
        }
        let name = track.name.clone();
        let target = song_target(&track);
        self.queue
            .update(cx, |queue, cx| queue.append_last(track, cx));
        Toasts::linked(Outcome::Done, "toast-last-track", name, target, cx);
    }

    pub fn play_last_all(
        &mut self,
        tracks: Vec<Track>,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        if self.queue.read(cx).current().is_none() {
            self.begin(tracks, 0, origin, cx);
            return;
        }
        self.queue
            .update(cx, |queue, cx| queue.append_last_all(tracks, origin, cx));
    }

    pub fn open_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        self.resolve_paths(paths, cx);
    }

    fn resolve_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let provider = self.session.read(cx).local_provider();
        let io = Io::global(cx);
        self.open = Some(cx.spawn(async move |this, cx| {
            let loaded = join(io.spawn(async move {
                let mut tracks = Vec::new();
                for path in paths {
                    match provider.track_from_path(&path) {
                        Some(track) => tracks.push(track),
                        None => {
                            log::warn!("local: cannot open {}", path.display());
                        }
                    }
                }
                anyhow::Ok(tracks)
            }))
            .await;

            this.update(cx, |this, cx| match loaded {
                Ok(tracks) if tracks.is_empty() => {}
                Ok(mut tracks) if tracks.len() == 1 => {
                    this.play_next(tracks.remove(0), cx);
                    this.next(cx);
                }
                Ok(tracks) => this.play_next_all(tracks, None, cx),
                Err(error) => log::warn!("playback: cannot open files: {error:#}"),
            })
            .ok();
        }));
    }

    pub fn insert_all(
        &mut self,
        tracks: Vec<Track>,
        gap: usize,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        if tracks.is_empty() {
            return;
        }
        if self.queue.read(cx).current().is_none() {
            self.begin(tracks, 0, origin, cx);
            return;
        }
        self.queue.update(cx, |queue, cx| {
            queue.insert_upcoming(gap, tracks, origin, cx)
        });
    }

    pub fn enqueue_pin(&mut self, pin: &Pin, gap: Option<usize>, cx: &mut Context<Self>) {
        let placement = QueuePlacement::Gap(gap.unwrap_or(usize::MAX));
        let id = pin.id.clone();
        let origin = Some(Origin::from(pin));

        match pin.kind {
            PinKind::Song => {
                let track = id.clone();
                self.enqueue_from("track", &id, None, placement, cx, move |client| {
                    Box::pin(async move { client.track(&track).await.map(|track| vec![track]) })
                });
            }
            PinKind::Album => {
                let album = id.clone();
                self.enqueue_from("album", &id, origin, placement, cx, move |client| {
                    Box::pin(async move { client.album_tracks(&album).await })
                });
            }
            PinKind::Playlist => {
                let playlist = id.clone();
                if crate::vault::is_own_playlist(&id) {
                    if let Some(tracks) = own_playlist_tracks(&id, cx) {
                        self.enqueue_collection_tracks(tracks, origin, placement, cx);
                    }
                    return;
                }
                self.enqueue_from("playlist", &id, origin, placement, cx, move |client| {
                    Box::pin(async move { client.playlist_tracks(&playlist).await })
                });
            }
            PinKind::Artist => {
                let artist = id.clone();
                self.enqueue_from("artist", &id, origin, placement, cx, move |client| {
                    Box::pin(
                        async move { client.artist(&artist).await.map(|found| found.top_tracks) },
                    )
                });
            }
        }
    }

    pub fn enqueue_album(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_album_at(origin, QueuePlacement::End, cx);
    }

    pub fn play_album_next(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_album_at(origin, QueuePlacement::Next, cx);
    }

    pub fn play_album_last(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_album_at(origin, QueuePlacement::Last, cx);
    }

    fn enqueue_album_at(
        &mut self,
        origin: Origin,
        placement: QueuePlacement,
        cx: &mut Context<Self>,
    ) {
        if let Some(tracks) = disk_album_tracks(&origin.id, cx) {
            self.enqueue_collection_tracks(tracks, Some(origin), placement, cx);
            return;
        }
        let id = origin.id.clone();
        let album = origin.id.clone();
        self.enqueue_from("album", &id, Some(origin), placement, cx, move |client| {
            Box::pin(async move { client.album_tracks(&album).await })
        });
    }

    fn play_album_of(&mut self, origin: Origin, cx: &mut Context<Self>) {
        if let Some(tracks) = disk_album_tracks(&origin.id, cx) {
            self.start_any(tracks, Some(origin), cx);
            return;
        }
        let album = origin.id.clone();
        self.gather(origin, cx, move |client| {
            Box::pin(async move {
                client
                    .album_tracks(&album)
                    .await
                    .map(|tracks| (tracks, None))
            })
        });
    }

    fn play_artist_of(&mut self, origin: Origin, cx: &mut Context<Self>) {
        if let Some(tracks) = disk_artist_tracks(&origin.id, cx) {
            self.start_any(tracks, Some(origin), cx);
            return;
        }
        let artist = origin.id.clone();
        self.gather(origin, cx, move |client| {
            Box::pin(async move {
                client
                    .artist(&artist)
                    .await
                    .map(|found| (found.top_tracks, None))
            })
        });
    }

    pub fn play_artist_next(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_artist_at(origin, QueuePlacement::Next, cx);
    }

    pub fn enqueue_artist(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_artist_at(origin, QueuePlacement::End, cx);
    }

    pub fn play_artist_last(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_artist_at(origin, QueuePlacement::Last, cx);
    }

    fn enqueue_artist_at(
        &mut self,
        origin: Origin,
        placement: QueuePlacement,
        cx: &mut Context<Self>,
    ) {
        if let Some(tracks) = disk_artist_tracks(&origin.id, cx) {
            self.enqueue_collection_tracks(tracks, Some(origin), placement, cx);
            return;
        }
        let id = origin.id.clone();
        let artist = origin.id.clone();
        self.enqueue_from("artist", &id, Some(origin), placement, cx, move |client| {
            Box::pin(async move { client.artist(&artist).await.map(|found| found.top_tracks) })
        });
    }

    pub fn enqueue_playlist(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_playlist_at(origin, QueuePlacement::End, cx);
    }

    pub fn play_playlist_next(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_playlist_at(origin, QueuePlacement::Next, cx);
    }

    pub fn play_playlist_last(&mut self, origin: Origin, cx: &mut Context<Self>) {
        self.enqueue_playlist_at(origin, QueuePlacement::Last, cx);
    }

    fn enqueue_playlist_at(
        &mut self,
        origin: Origin,
        placement: QueuePlacement,
        cx: &mut Context<Self>,
    ) {
        if crate::vault::is_own_playlist(&origin.id) {
            if let Some(tracks) = own_playlist_tracks(&origin.id, cx) {
                self.enqueue_collection_tracks(tracks, Some(origin), placement, cx);
            }
            return;
        }
        let id = origin.id.clone();
        let playlist = origin.id.clone();
        self.enqueue_from(
            "playlist",
            &id,
            Some(origin),
            placement,
            cx,
            move |client| Box::pin(async move { client.playlist_tracks(&playlist).await }),
        );
    }

    fn enqueue_collection_tracks(
        &mut self,
        tracks: Vec<Track>,
        origin: Option<Origin>,
        placement: QueuePlacement,
        cx: &mut Context<Self>,
    ) {
        match placement {
            QueuePlacement::Next => self.play_next_all(tracks, origin, cx),
            QueuePlacement::End => self.enqueue_all(tracks, origin, cx),
            QueuePlacement::Last => self.play_last_all(tracks, origin, cx),
            QueuePlacement::Gap(gap) => self.insert_all(tracks, gap, origin, cx),
        }
    }

    fn play_playlist_of(&mut self, origin: Origin, cx: &mut Context<Self>) {
        let playlist = origin.id.clone();
        if crate::vault::is_own_playlist(&playlist) {
            if let Some(tracks) = own_playlist_tracks(&playlist, cx) {
                self.start_any(tracks, Some(origin), cx);
            }
            return;
        }
        self.gather(origin, cx, move |client| {
            Box::pin(async move {
                client
                    .playlist_tracks(&playlist)
                    .await
                    .map(|tracks| (tracks, None))
            })
        });
    }

    fn client_for(&self, id: &str, cx: &Context<Self>) -> Option<Arc<dyn MusicApi>> {
        let session = self.session.read(cx);
        match music::is_local_id(id) {
            true => session.local_client(),
            false => session.client(),
        }
    }

    fn stations(&self, id: &str, cx: &Context<Self>) -> bool {
        self.session
            .read(cx)
            .capabilities_of(crate::Shelf::of(id))
            .radio
    }

    fn enqueue_from<F>(
        &mut self,
        source: &'static str,
        id: &str,
        origin: Option<Origin>,
        placement: QueuePlacement,
        cx: &mut Context<Self>,
        tracks: F,
    ) where
        F: FnOnce(Arc<dyn MusicApi>) -> Fetch + Send + 'static,
    {
        if self.enqueue.is_some() {
            return;
        }
        let Some(client) = self.client_for(id, cx) else {
            return;
        };
        let io = Io::global(cx);
        self.enqueue = Some(cx.spawn(async move |this, cx| {
            let loaded = join(io.spawn(async move { tracks(client).await })).await;
            this.update(cx, |this, cx| {
                this.enqueue = None;
                match loaded {
                    Ok(tracks) => {
                        let queued = this.queue.read(cx).current().is_some();
                        match placement {
                            QueuePlacement::Next => this.play_next_all(tracks, origin, cx),
                            QueuePlacement::End => this.enqueue_all(tracks, origin, cx),
                            QueuePlacement::Last => this.play_last_all(tracks, origin, cx),
                            QueuePlacement::Gap(gap) => this.insert_all(tracks, gap, origin, cx),
                        }
                        if queued && let Some(key) = placement.toast(source) {
                            Toasts::show(Outcome::Done, key, cx);
                        }
                    }
                    Err(error) => {
                        log::error!("playback: cannot enqueue {source}: {error:#}");
                        Toasts::show(Outcome::Failed, "toast-queue-failed", cx);
                    }
                }
            })
            .ok();
        }));
    }

    pub fn origin<'a>(&self, cx: &'a App) -> Option<&'a Origin> {
        self.queue.read(cx).origin()
    }

    pub fn playing_from(&self, origin: &Origin, cx: &App) -> Option<bool> {
        match self.origin(cx) == Some(origin) {
            true => self.control(),
            false => None,
        }
    }

    fn leave_station(&mut self) {
        self.station = None;
        self.topping = None;
        self.dry = 0;
    }

    fn begin(
        &mut self,
        tracks: Vec<Track>,
        index: usize,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self
            .queue
            .update(cx, |queue, cx| queue.start(tracks, index, origin, cx))
        else {
            return;
        };
        self.leave_station();
        self.play_remote(&track, cx);
    }

    fn gather<F>(&mut self, origin: Origin, cx: &mut Context<Self>, tracks: F)
    where
        F: FnOnce(Arc<dyn MusicApi>) -> Gathered + Send + 'static,
    {
        let Some(client) = self.client_for(&origin.id, cx) else {
            return;
        };

        let io = Io::global(cx);
        if !self.has_active_playback() {
            self.state = PlaybackState::Loading;
            cx.notify();
        }

        self.fetch = Some(cx.spawn(async move |this, cx| {
            let loaded = join(io.spawn(async move { tracks(client).await })).await;

            this.update(cx, |this, cx| match loaded {
                Ok((tracks, next)) => {
                    this.prepare_collection_play(Some(&origin), cx);
                    let index = this.opener(&tracks, cx).unwrap_or_default();
                    let station = next.map(|next| Station {
                        origin: origin.clone(),
                        next,
                    });
                    this.begin(tracks, index, Some(origin), cx);
                    this.station = station;
                }
                Err(error) if this.has_active_playback() => {
                    log::error!("playback: cannot load context: {error:#}");
                }
                Err(error) => {
                    let reason = crate::blamed(&error, cx);
                    this.failed(reason, cx);
                }
            })
            .ok();
        }));
    }

    pub fn next(&mut self, cx: &mut Context<Self>) {
        self.fetch = None;
        let start = self.burst();
        self.follow_queue(start, cx);
    }

    pub fn remove_from_queue(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let current_removed = self
            .queue
            .update(cx, |queue, cx| queue.remove_tracks(ids, cx));
        if !current_removed {
            return;
        }
        self.pause(cx);
        self.track = None;
        self.next(cx);
    }

    fn burst(&mut self) -> Start {
        let now = Instant::now();
        let rapid = self
            .skipped
            .replace(now)
            .is_some_and(|last| now.duration_since(last) < SKIP_DEBOUNCE);
        match rapid {
            true => Start::Burst,
            false => Start::Skip,
        }
    }

    fn preload_next(&mut self, position: Duration, cx: &Context<Self>) {
        let Some(duration) = self.track.as_ref().map(|track| track.duration) else {
            return;
        };
        if duration.is_zero()
            || self.state != PlaybackState::Playing
            || duration.saturating_sub(position) > PRELOAD_BEFORE_END + self.blend.crossfade()
        {
            return;
        }
        self.preload_upcoming(true, cx);
    }

    fn preload_upcoming(&mut self, segue: bool, cx: &Context<Self>) {
        let next = match self.repeat != Repeat::One {
            true => self.queue.read(cx).upcoming().next().cloned(),
            false => None,
        };
        let Some(next) = next else {
            self.preloaded = None;
            return;
        };

        self.preload_internal(&next, segue, cx);
    }

    pub fn radio(&self) -> bool {
        self.radio
    }

    pub fn toggle_radio(&mut self, cx: &mut Context<Self>) {
        self.radio = !self.radio;
        let radio = self.radio;
        self.settings
            .update(cx, |settings, cx| settings.set_radio(radio, cx));
        match radio {
            true => self.suggest_similar(cx),
            false => self.forget_similar(cx),
        }
    }

    pub fn play_similar(&mut self, index: usize, cx: &mut Context<Self>) {
        self.fetch = None;
        let Some(track) = self
            .queue
            .update(cx, |queue, cx| queue.play_similar(index, cx))
        else {
            return;
        };
        self.leave_station();
        self.load_after(&track, Start::Pick, cx);
    }

    fn forget_similar(&mut self, cx: &mut Context<Self>) {
        self.seeded = None;
        self.suggest = None;
        self.queue.update(cx, |queue, cx| queue.clear_similar(cx));
        cx.notify();
    }

    fn seed(&self, cx: &Context<Self>) -> Option<Track> {
        self.queue.read(cx).current().cloned()
    }

    fn continue_station(&mut self, cx: &mut Context<Self>) {
        if self.topping.is_some() || self.queue.read(cx).upcoming().len() >= RADIO_LOOKAHEAD {
            return;
        }
        let Some(station) = self.station.clone() else {
            return;
        };
        let Some(client) = self.client_for(&station.origin.id, cx) else {
            return;
        };

        let heard = self.queue.read(cx).ids();
        let io = Io::global(cx);
        self.topping = Some(cx.spawn(async move |this, cx| {
            let seed = station.origin.id.clone();
            let token = station.next.clone();
            let loaded = join(io.spawn(async move {
                let (mut tracks, next) = client.track_radio(&seed, Some(&token)).await?;
                unheard(&mut tracks, &heard);
                anyhow::Ok((tracks, next))
            }))
            .await;

            this.update(cx, |this, cx| {
                this.topping = None;
                if this.station.as_ref() != Some(&station) {
                    return;
                }
                match loaded {
                    Ok((tracks, next)) => {
                        this.dry = match tracks.is_empty() {
                            true => this.dry.saturating_add(1),
                            false => 0,
                        };
                        this.station =
                            next.filter(|_| this.dry < STATION_DRY_LIMIT)
                                .map(|next| Station {
                                    origin: station.origin.clone(),
                                    next,
                                });
                        let idle = this.track.is_none() && !this.queue.read(cx).has_next();
                        this.queue.update(cx, |queue, cx| {
                            queue.extend_context(tracks, station.origin.clone(), cx)
                        });
                        if idle {
                            this.follow_queue(Start::Segue, cx);
                        }
                    }
                    Err(error) => {
                        this.station = None;
                        log::warn!("playback: cannot continue the station: {error:#}");
                    }
                }
                if this.station.is_none() {
                    this.stranded(cx);
                }
            })
            .ok();
        }));
    }

    fn stranded(&mut self, cx: &mut Context<Self>) {
        if self.track.is_some() || self.queue.read(cx).has_next() {
            return;
        }
        let ended = self.seed(cx);
        self.advance(ended, cx);
    }

    fn suggest_similar(&mut self, cx: &mut Context<Self>) {
        if !self.radio {
            return;
        }
        let held = self.queue.read(cx).similar().len();
        if held > 0 && self.queue.read(cx).len() >= RADIO_LOOKAHEAD {
            return;
        }
        let Some(seed) = self.seed(cx) else {
            return self.forget_similar(cx);
        };
        let Some(id) = seed.id.clone() else {
            return self.forget_similar(cx);
        };
        if !self.stations(&id, cx) {
            return self.forget_similar(cx);
        }
        if self.seeded.as_deref() == Some(id.as_str()) {
            return;
        }
        let Some(client) = self.client_for(&id, cx) else {
            return self.forget_similar(cx);
        };

        let queued = self.queue.read(cx).ids();
        self.seeded = Some(id.clone());
        let origin = Origin::radio(id.clone()).named(seed.name);
        let io = Io::global(cx);
        self.suggest = Some(cx.spawn(async move |this, cx| {
            let loaded = join(io.spawn(async move {
                let (mut tracks, _) = client.track_radio(&id, None).await?;
                unheard(&mut tracks, &queued);
                tracks.truncate(SIMILAR_LIMIT);
                anyhow::Ok(tracks)
            }))
            .await;

            this.update(cx, |this, cx| match loaded {
                Ok(_) if !this.radio => {}
                Ok(tracks) => this.queue.update(cx, |queue, cx| match held {
                    0 => queue.suggest(tracks, origin, cx),
                    _ => queue.extend_similar(tracks, origin, cx),
                }),
                Err(error) => {
                    this.seeded = None;
                    log::warn!("playback: cannot load similar tracks: {error:#}");
                    crate::noted(&error, cx);
                }
            })
            .ok();
        }));
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn set_repeat(&mut self, repeat: Repeat, cx: &mut Context<Self>) {
        if self.repeat == repeat {
            return;
        }
        self.repeat = repeat;
        self.settings
            .update(cx, |settings, cx| settings.set_repeat(repeat, cx));
        cx.notify();
    }

    pub fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        let repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.set_repeat(repeat, cx);
    }

    pub fn toggle_repeat(&mut self, cx: &mut Context<Self>) {
        let repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All | Repeat::One => Repeat::Off,
        };
        self.set_repeat(repeat, cx);
    }

    fn advance(&mut self, ended: Option<Track>, cx: &mut Context<Self>) {
        match self.repeat {
            Repeat::One => match ended {
                Some(track) => self.load_after(&track, Start::Segue, cx),
                None => self.segue_queue(cx),
            },
            Repeat::All if !self.queue.read(cx).has_next() => {
                self.fetch = None;
                if let Some(track) = self.queue.update(cx, |queue, cx| queue.rewind(cx)) {
                    self.follow_after(track, Start::Segue, cx);
                }
            }
            _ if self.topping.is_some() && !self.queue.read(cx).has_next() => {
                self.fetch = None;
            }
            _ if self.radio && !self.queue.read(cx).has_next() => {
                let seed = ended
                    .or_else(|| self.track.clone())
                    .filter(|seed| seed.id.as_deref().is_some_and(|id| self.stations(id, cx)));
                match seed {
                    Some(seed) => self.extend_radio(&seed, cx),
                    None => self.segue_queue(cx),
                }
            }
            _ => self.segue_queue(cx),
        }
    }

    fn segue_queue(&mut self, cx: &mut Context<Self>) {
        self.fetch = None;
        self.follow_queue(Start::Segue, cx);
    }

    fn extend_radio(&mut self, seed: &Track, cx: &mut Context<Self>) {
        let Some(id) = seed.id.clone() else {
            return self.next(cx);
        };
        let Some(client) = self.client_for(&id, cx) else {
            return self.next(cx);
        };

        let origin = Origin::radio(id.clone()).named(seed.name.clone());
        let io = Io::global(cx);
        let heard = self.queue.read(cx).ids();
        self.fetch = Some(cx.spawn(async move |this, cx| {
            let loaded = join(io.spawn(async move {
                let (mut tracks, _) = client.track_radio(&id, None).await?;
                unheard(&mut tracks, &heard);
                anyhow::Ok(tracks)
            }))
            .await;

            this.update(cx, |this, cx| match loaded {
                Ok(tracks) if !tracks.is_empty() => {
                    this.queue
                        .update(cx, |queue, cx| queue.append_all(tracks, Some(origin), cx));
                    this.leave_station();
                    this.follow_queue(Start::Segue, cx);
                }
                Ok(_) => log::warn!("playback: radio returned no tracks"),
                Err(error) => log::warn!("playback: cannot extend radio: {error:#}"),
            })
            .ok();
        }));
    }

    fn follow_queue(&mut self, start: Start, cx: &mut Context<Self>) {
        let Some(track) = self.playable_next(cx) else {
            return;
        };
        self.load_after(&track, start, cx);
    }

    fn playable_next(&mut self, cx: &mut Context<Self>) -> Option<Track> {
        loop {
            let suggested = self.queue.read(cx).next_is_suggested();
            let track = self.queue.update(cx, |queue, cx| queue.next(cx))?;
            if suggested {
                self.leave_station();
            }
            if track.playable {
                return Some(track);
            }
        }
    }

    fn follow_after(&mut self, track: Track, start: Start, cx: &mut Context<Self>) {
        let track = match track.playable {
            true => Some(track),
            false => self.playable_next(cx),
        };
        let Some(track) = track else {
            return;
        };
        self.load_after(&track, start, cx);
    }

    pub fn has_previous(&self, cx: &App) -> bool {
        self.track.is_some() || self.queue.read(cx).has_previous()
    }

    fn restarts(&self, cx: &App) -> bool {
        self.track.is_some()
            && (self.live_position() > RESTART_WINDOW || !self.queue.read(cx).has_previous())
    }

    pub fn previous(&mut self, cx: &mut Context<Self>) {
        if self.restarts(cx) {
            return self.seek(Duration::ZERO, cx);
        }
        self.fetch = None;
        let start = self.burst();
        let Some(track) = self.queue.update(cx, |queue, cx| queue.previous(cx)) else {
            return;
        };
        self.load_after(&track, start, cx);
    }

    pub fn play_past(&mut self, index: usize, cx: &mut Context<Self>) {
        self.fetch = None;
        let Some(track) = self
            .queue
            .update(cx, |queue, cx| queue.play_past(index, cx))
        else {
            return;
        };
        self.load_after(&track, Start::Pick, cx);
    }

    pub fn play_upcoming(&mut self, index: usize, cx: &mut Context<Self>) {
        self.fetch = None;
        let Some(track) = self
            .queue
            .update(cx, |queue, cx| queue.play_upcoming(index, cx))
        else {
            return;
        };
        self.load_after(&track, Start::Pick, cx);
    }

    pub fn resume(&mut self, cx: &mut Context<Self>) {
        self.intent = Intent::Play;
        if let Some(at) = self.resume_at {
            if !self.resume_ready {
                return self.reload_and_seek(at, cx);
            }
            self.resume_at = None;
            self.resume_ready = false;
        }
        if self
            .paused_at
            .take()
            .is_some_and(|since| since.elapsed().unwrap_or(STALE_PAUSE) >= STALE_PAUSE)
        {
            log::info!("playback: paused too long to trust the engine, reloading the track");
            return self.reload_and_seek(self.position, cx);
        }
        if let Some(engine) = self.active_engine() {
            engine.play();
            cx.notify();
        }
    }

    fn reload_and_seek(&mut self, at: Duration, cx: &mut Context<Self>) {
        let Some(track) = self.track.clone() else {
            return;
        };
        if self.active_engine().is_none() {
            return;
        }
        self.load_from(&track, at, Start::Pick, cx);
    }

    fn prepare_resume(&mut self, cx: &mut Context<Self>) {
        self.resume_ready = false;
        let Some(at) = self.resume_at else {
            return;
        };
        let Some(track) = self.track.clone() else {
            return;
        };
        let Some(id) = track.id.as_deref().filter(|_| track.playable) else {
            return;
        };
        let id = crate::vault::downloaded_source(id, cx).unwrap_or_else(|| id.to_owned());
        self.source_id = Some(id.clone());
        if self.spotify_match_needed(&id, cx) {
            return;
        }
        let Some(engine) = self.engine_for(&id) else {
            return;
        };
        match engine.load_paused_at(&id, at) {
            Ok(()) => {
                self.resume_ready = true;
                self.state = PlaybackState::Paused;
                self.position = at;
                self.clock.reset(at, false);
            }
            Err(error) => log::warn!(
                "playback: cannot prepare {} for resume: {error:#}",
                track.name
            ),
        }
        cx.notify();
    }

    fn adopt(&mut self, cx: &mut Context<Self>) {
        if self.track.is_some() || !self.queue.read(cx).is_empty() {
            return;
        }
        let Some(slug) = self.session.read(cx).provider_slug() else {
            return;
        };
        let Some(resume) = self
            .settings
            .read(cx)
            .resume()
            .filter(|resume| resume.provider == slug)
            .cloned()
        else {
            return;
        };

        let at = Duration::from_secs_f32(resume.position.max(0.));
        let Some(track) = self.queue.update(cx, |queue, cx| queue.revive(resume, cx)) else {
            return;
        };
        self.track = Some(track);
        self.state = PlaybackState::Paused;
        self.position = at;
        self.clock.reset(at, false);
        self.stored = at;
        self.resume_at = Some(at);
        self.prepare_resume(cx);
    }

    fn remember(&mut self, force: bool, cx: &mut Context<Self>) {
        let position = self.position;
        if !force && position.abs_diff(self.stored) < RESUME_STEP {
            return;
        }
        self.stored = position;
        let seconds = position.as_secs_f32();
        self.settings
            .update(cx, |settings, cx| settings.set_resume_position(seconds, cx));
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.intent = Intent::Pause;
        if let Some(engine) = self.active_engine() {
            engine.pause();
            cx.notify();
        }
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        match self.wants_playing() {
            true => self.pause(cx),
            false => self.resume(cx),
        }
    }

    pub fn sleep(&self) -> Option<Sleep> {
        self.sleep
    }

    pub fn set_sleep(&mut self, sleep: Option<Sleep>, cx: &mut Context<Self>) {
        self.sleep = sleep;
        self.sleep_task = match sleep {
            Some(Sleep::After(after)) => Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update(cx, |this, cx| {
                    this.sleep = None;
                    this.pause(cx);
                    cx.notify();
                })
                .ok();
            })),
            _ => None,
        };
        cx.notify();
    }

    fn doze(&mut self, cx: &mut Context<Self>) {
        self.sleep = None;
        self.sleep_task = None;
        self.fetch = None;
        let Some(track) = self.playable_next(cx) else {
            return;
        };
        self.track = Some(track);
        self.resume_at = Some(Duration::ZERO);
        self.remember(true, cx);
        self.prepare_resume(cx);
    }

    fn hold_next(&mut self, cx: &mut Context<Self>) {
        self.fetch = None;
        self.track = self.playable_next(cx);
        self.source_id = None;
        if self.track.is_some() {
            self.hold(Duration::ZERO, cx);
            self.remember(true, cx);
        }
    }

    fn hold(&mut self, at: Duration, cx: &mut Context<Self>) {
        self.intent = Intent::Pause;
        self.state = PlaybackState::Paused;
        self.position = at;
        self.clock.reset(at, false);
        self.resume_at = Some(at);
        self.resume_ready = false;
        cx.notify();
    }

    pub fn wants_playing(&self) -> bool {
        self.intent == Intent::Play && self.track.is_some()
    }

    pub fn control(&self) -> Option<bool> {
        self.has_active_playback().then(|| self.wants_playing())
    }

    pub fn play_origin(&mut self, origin: Origin, cx: &mut Context<Self>) {
        match origin.whence {
            Whence::Album => self.play_album_of(origin, cx),
            Whence::Playlist => self.play_playlist_of(origin, cx),
            Whence::Artist => self.play_artist_of(origin, cx),
            Whence::Radio => self.play_radio_of(origin, cx),
            Whence::Saved | Whence::Local => {}
        }
    }

    pub fn toggle_origin(&mut self, origin: &Origin, cx: &mut Context<Self>) {
        match self.playing_from(origin, cx) {
            Some(_) => self.toggle_play(cx),
            None => self.play_origin(origin.clone(), cx),
        }
    }

    pub fn seek(&mut self, position: Duration, cx: &mut Context<Self>) {
        if self.resume_at.is_some() {
            self.resume_at = Some(position);
            if self.resume_ready
                && let Some(engine) = self.active_engine()
            {
                engine.seek(position);
            }
            self.position = position;
            self.clock.reset(position, false);
            self.remember(true, cx);
            cx.notify();
            return;
        }
        if self.active_engine().is_none() {
            return;
        }
        self.position = position;
        self.clock.reset(position, false);
        self.seek_target = Some(position);
        match (self.state == PlaybackState::Playing, self.seek_in_flight) {
            (true, Some(_)) => self.seek_next = Some(position),
            (true, None) => {
                self.seek_in_flight = Some(position);
                self.stale_positions = 0;
                self.send_seek(position);
            }
            (false, _) => self.send_seek(position),
        }
        cx.notify();
    }

    fn send_seek(&self, position: Duration) {
        if let Some(engine) = self.active_engine() {
            engine.seek(position);
        }
    }

    fn landed(&mut self, at: Duration) -> Duration {
        match self.seek_target.take() {
            Some(target) if at < target && target - at < SEEK_SNAP => target,
            _ => at,
        }
    }

    fn follow_up_seek(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.seek_next.take() {
            self.seek(next, cx);
        }
    }

    pub fn seek_fraction(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let Some(total) = self
            .track
            .as_ref()
            .map(|track| track.duration)
            .filter(|total| !total.is_zero())
        else {
            return;
        };

        let position = Duration::from_secs_f32(total.as_secs_f32() * fraction.clamp(0., 1.));
        self.seek(position, cx);
    }

    pub fn state(&self) -> &PlaybackState {
        &self.state
    }

    pub fn position(&self) -> Duration {
        self.position
    }

    pub fn live_position(&self) -> Duration {
        let live = match self.state == PlaybackState::Playing {
            true => self.clock.now(),
            false => self.position,
        };
        match self.track.as_ref().map(|track| track.duration) {
            Some(total) if !total.is_zero() => live.min(total),
            _ => live,
        }
    }

    pub fn track(&self) -> Option<&Track> {
        self.track.as_ref()
    }

    pub fn progress(&self) -> f32 {
        let Some(total) = self.track.as_ref().map(|track| track.duration) else {
            return 0.;
        };
        if total.is_zero() {
            return 0.;
        }
        (self.position.as_secs_f32() / total.as_secs_f32()).clamp(0., 1.)
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.state, PlaybackState::Loading)
    }

    fn has_active_playback(&self) -> bool {
        self.track.is_some()
            && matches!(
                self.state,
                PlaybackState::Playing | PlaybackState::Paused | PlaybackState::Loading
            )
    }

    pub fn volume(&self) -> f32 {
        self.level
    }

    pub fn set_volume(&mut self, level: f32, cx: &mut Context<Self>) {
        self.level = level.clamp(0., 1.);
        self.settings
            .update(cx, |settings, cx| settings.set_volume(self.level, cx));
        let level = gain(self.level);
        if let Some(engine) = self.engine.as_ref() {
            engine.set_gain(level);
        }
        if let Some(engine) = self.local_engine.as_ref() {
            engine.set_gain(level);
        }
        cx.notify();
    }

    pub fn normalisation(&self) -> bool {
        self.normalisation
    }

    pub fn gapless(&self) -> bool {
        self.gapless
    }

    pub fn equalizer(&self) -> bool {
        self.equalizer.enabled()
    }

    pub fn equalizer_gains(&self) -> Gains {
        self.equalizer.gains()
    }

    pub fn set_equalizer(&mut self, on: bool, cx: &mut Context<Self>) {
        self.equalizer.set_enabled(on);
        self.settings
            .update(cx, |settings, cx| settings.set_equalizer(on, cx));
        cx.notify();
    }

    pub fn set_equalizer_gains(&mut self, gains: &Gains, cx: &mut Context<Self>) {
        self.equalizer.set_gains(gains);
        self.settings
            .update(cx, |settings, cx| settings.set_equalizer_gains(gains, cx));
        cx.notify();
    }

    pub fn set_equalizer_gain(&mut self, band: usize, gain: f32, cx: &mut Context<Self>) {
        let mut gains = self.equalizer.gains();
        let Some(slot) = gains.get_mut(band) else {
            return;
        };
        *slot = gain;
        self.set_equalizer_gains(&gains, cx);
    }

    pub fn crossfade(&self) -> u32 {
        self.blend.crossfade_secs()
    }

    pub fn set_crossfade(&mut self, secs: u32, cx: &mut Context<Self>) {
        self.blend.set_crossfade(secs);
        let secs = self.blend.crossfade_secs();
        self.settings
            .update(cx, |settings, cx| settings.set_crossfade(secs, cx));
        cx.notify();
    }

    pub fn skip_silence(&self) -> bool {
        self.blend.skip_silence()
    }

    pub fn set_skip_silence(&mut self, on: bool, cx: &mut Context<Self>) {
        self.blend.set_skip_silence(on);
        self.settings
            .update(cx, |settings, cx| settings.set_skip_silence(on, cx));
        cx.notify();
    }

    pub fn set_gapless(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.gapless == on {
            return;
        }
        self.gapless = on;
        self.settings
            .update(cx, |settings, cx| settings.set_gapless(on, cx));
        self.restart_engine(cx);
    }

    pub fn set_normalisation(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.normalisation == on {
            return;
        }
        self.normalisation = on;
        self.settings
            .update(cx, |settings, cx| settings.set_normalisation(on, cx));
        self.restart_engine(cx);
    }

    fn local_active(&self) -> bool {
        self.track.is_some() && self.source_id.as_deref().is_some_and(music::is_local_id)
    }

    fn restart_engine(&mut self, cx: &mut Context<Self>) {
        let playback = match self.engine.is_some() {
            true => self.session.read(cx).playback(),
            false => None,
        };
        let Some(playback) = playback else {
            return cx.notify();
        };

        match self.local_active() {
            true => self.start_engine(playback, cx),
            false => self.rebind(playback, cx),
        }
    }

    fn restart_output(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.track.clone() else {
            return;
        };
        let at = self.live_position();
        let local = self.local_active();
        let playback = match local {
            true => self.session.read(cx).local_playback(),
            false => self.session.read(cx).playback(),
        };
        let Some(playback) = playback else {
            return;
        };

        log::info!("playback: restarting after the audio output changed");
        match local {
            true => {
                self.local_task = None;
                self.local_engine = None;
                self.start_local_engine(playback, cx);
            }
            false => {
                self.task = None;
                self.engine = None;
                self.start_engine(playback, cx);
            }
        }
        self.load_from(&track, at, Start::Pick, cx);
    }

    fn ask_for_reconnect(&mut self, cx: &mut Context<Self>) -> bool {
        if self.track.is_none() {
            return false;
        }
        self.awaiting_reconnect = self
            .session
            .update(cx, |session, cx| session.reconnect_if_stale(cx));
        self.awaiting_reconnect
    }

    fn rebind(&mut self, playback: Arc<dyn PlaybackFactory>, cx: &mut Context<Self>) {
        let resume = self.state == PlaybackState::Playing || self.awaiting_reconnect;
        self.awaiting_reconnect = false;
        let at = self.position;
        self.task = None;
        self.engine = None;
        self.preloaded = None;
        self.blocked_until = None;
        if self.track.is_some() {
            self.resume_at = Some(at);
        }
        self.start_engine(playback, cx);
        if resume {
            self.resume(cx);
        }
    }

    fn start_engine(&mut self, playback: Arc<dyn PlaybackFactory>, cx: &mut Context<Self>) {
        let config = PlaybackConfig {
            normalisation: self.normalisation,
            gapless: self.gapless,
            position_interval: POSITION_INTERVAL,
            gain: gain(self.level),
            equalizer: self.equalizer.clone(),
            blend: self.blend.clone(),
        };
        let (engine, events) = playback.start(config);

        self.listen(events, false, cx);
        self.engine = Some(engine);
        self.refused = None;
        if !self.local_active() {
            self.state = PlaybackState::Idle;
            self.position = Duration::ZERO;
            self.clock.reset(Duration::ZERO, false);
        }
        self.prepare_resume(cx);
        cx.notify();
    }

    fn start_local_engine(&mut self, playback: Arc<dyn PlaybackFactory>, cx: &mut Context<Self>) {
        let config = PlaybackConfig {
            normalisation: self.normalisation,
            gapless: self.gapless,
            position_interval: POSITION_INTERVAL,
            gain: gain(self.level),
            equalizer: self.equalizer.clone(),
            blend: self.blend.clone(),
        };
        let (engine, events) = playback.start(config);

        self.listen(events, true, cx);
        self.local_engine = Some(engine);
        self.prepare_resume(cx);
    }

    fn listen(&mut self, mut events: Box<dyn PlaybackEvents>, local: bool, cx: &mut Context<Self>) {
        let task = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |this, cx| this.on_backend_event(event, local, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        match local {
            true => self.local_task = task,
            false => self.task = task,
        }
    }

    fn on_backend_event(&mut self, event: BackendEvent, local: bool, cx: &mut Context<Self>) {
        if local != self.local_active() {
            return;
        }
        let current_id = self.track.as_ref().and(self.source_id.as_deref());
        if let Some(event_id) = event.id()
            && current_id != Some(event_id)
        {
            return;
        }
        match event {
            BackendEvent::Position { .. }
            | BackendEvent::Length { .. }
            | BackendEvent::Downloaded { .. }
            | BackendEvent::Loading { .. }
            | BackendEvent::OutputChanged => {}
            BackendEvent::Playing { .. }
            | BackendEvent::Paused { .. }
            | BackendEvent::Seeked { .. } => {
                self.seek_in_flight = None;
            }
            _ => {
                self.seek_in_flight = None;
                self.seek_next = None;
            }
        }
        match event {
            BackendEvent::OutputChanged => self.restart_output(cx),
            BackendEvent::Unavailable { .. }
            | BackendEvent::Throttled { .. }
            | BackendEvent::Refused
                if self.resume_ready =>
            {
                self.resume_ready = false;
                self.state = PlaybackState::Paused;
                log::warn!("playback: cannot hold the restored track, waiting for play");
            }
            BackendEvent::Loading { at, .. } => {
                self.state = PlaybackState::Loading;
                self.position = at;
                self.clock.reset(at, false);
            }
            BackendEvent::Playing { at, .. } => {
                let at = self.landed(at);
                let started = self.state != PlaybackState::Playing;
                self.intent = Intent::Play;
                self.state = PlaybackState::Playing;
                self.paused_at = None;
                self.failures = 0;
                self.throttles = 0;
                self.position = at;
                self.clock.reset(at, true);
                if started {
                    cx.emit(PlaybackEvent::StartedPlayback);
                }
                self.follow_up_seek(cx);
            }
            BackendEvent::Paused { at, .. } => {
                self.intent = Intent::Pause;
                self.state = PlaybackState::Paused;
                self.paused_at = Some(SystemTime::now());
                self.position = at;
                self.clock.reset(at, false);
                self.remember(true, cx);
                cx.emit(PlaybackEvent::Paused);
                self.follow_up_seek(cx);
            }
            BackendEvent::Seeked { at, .. } => {
                let at = self.landed(at);
                self.position = at;
                self.clock.reset(at, self.state == PlaybackState::Playing);
                self.remember(true, cx);
                cx.emit(PlaybackEvent::Seeked);
                self.follow_up_seek(cx);
            }
            BackendEvent::Position { at, .. } => {
                let mut failed = false;
                if self.seek_in_flight.is_some() {
                    self.stale_positions += 1;
                    if self.stale_positions <= STALE_POSITIONS {
                        return;
                    }
                    log::warn!("playback: the seek did not land, carrying on from {at:?}");
                    self.seek_in_flight = None;
                    failed = true;
                }
                self.position = at;
                match (self.state == PlaybackState::Playing, failed) {
                    (true, true) => self.clock.reset(at, true),
                    (true, false) => self.clock.correct(at),
                    (false, _) => self.clock.reset(at, false),
                }
                self.remember(false, cx);
                self.preload_next(at, cx);
                if failed {
                    self.follow_up_seek(cx);
                }
            }
            BackendEvent::Downloaded { .. } => self.preload_upcoming(false, cx),
            BackendEvent::Length { duration, .. } => {
                if let Some(track) = self.track.as_mut()
                    && !duration.is_zero()
                    && track.duration != duration
                {
                    track.duration = duration;
                }
            }
            BackendEvent::Ended { .. } => {
                let ended = self.track.take();
                self.state = PlaybackState::Idle;
                self.position = Duration::ZERO;
                self.clock.reset(Duration::ZERO, false);
                cx.emit(PlaybackEvent::EndedPlayback);
                match self.sleep == Some(Sleep::EndOfTrack) {
                    true => self.doze(cx),
                    false => self.advance(ended, cx),
                }
            }
            BackendEvent::Throttled { .. } => self.throttled(cx),
            BackendEvent::Unavailable { .. } if !local && self.ask_for_reconnect(cx) => {
                self.state = PlaybackState::Loading;
                log::warn!("playback: the provider went stale, waiting for a reconnect");
            }
            BackendEvent::Unavailable { .. } => {
                let failed = self.track.take();
                let target = failed.as_ref().and_then(song_target);
                let name = failed
                    .as_ref()
                    .map_or_else(|| "?".to_owned(), |track| track.name.clone());
                log::warn!(
                    "playback: {name} failed to load, backing off {}s",
                    KEY_COOLDOWN.as_secs()
                );
                self.blocked_until = Some(Instant::now() + KEY_COOLDOWN);
                self.failures = self.failures.saturating_add(1);
                self.state = PlaybackState::Idle;
                self.position = Duration::ZERO;
                self.clock.reset(Duration::ZERO, false);
                let exhausted = self.failures >= FAILURE_LIMIT;
                match exhausted {
                    true => {
                        log::warn!("playback: {FAILURE_LIMIT} tracks failed in a row, stopping");
                        Toasts::show(Outcome::Failed, "toast-playback-stopped", cx);
                    }
                    false => {
                        Toasts::linked(Outcome::Failed, "toast-track-unplayable", name, target, cx)
                    }
                }
                cx.emit(PlaybackEvent::EndedPlayback);
                match (exhausted || self.intent == Intent::Pause, self.repeat) {
                    (true, _) => self.hold_next(cx),
                    (false, Repeat::One) => self.segue_queue(cx),
                    (false, _) => self.advance(failed, cx),
                }
            }
            BackendEvent::Refused => {
                self.refuse(cx);
                cx.emit(PlaybackEvent::EndedPlayback);
            }
            BackendEvent::Gated => {
                self.gate(cx);
                cx.emit(PlaybackEvent::EndedPlayback);
            }
        }
        cx.notify();
    }

    fn teardown(&mut self, cx: &mut Context<Self>) {
        self.task = None;
        self.engine = None;

        if !self.local_active() {
            self.load = None;
            self.fetch = None;
            self.enqueue = None;
            self.suggest = None;
            self.seeded = None;
            self.leave_station();
            self.preloaded = None;
            self.skipped = None;
            self.blocked_until = None;
            self.failures = 0;
            self.throttles = 0;
            self.paused_at = None;
            self.refused = None;
            self.track = None;
            self.state = PlaybackState::Idle;
            self.position = Duration::ZERO;
            self.clock.reset(Duration::ZERO, false);
            self.resume_at = None;
            self.seek_in_flight = None;
            self.seek_next = None;
            self.seek_target = None;
            self.resume_ready = false;
            self.awaiting_reconnect = false;
            self.stored = Duration::ZERO;
            self.sleep = None;
            self.sleep_task = None;
        }
        cx.notify();
    }

    fn failed(&mut self, problem: String, cx: &mut Context<Self>) {
        log::error!("playback: {problem}");
        self.state = PlaybackState::Failed(problem);
        cx.notify();
    }

    fn throttled(&mut self, cx: &mut Context<Self>) {
        let Some(track) = self.track.clone() else {
            return;
        };
        let provider = self
            .session
            .read(cx)
            .provider_name()
            .unwrap_or("this provider")
            .to_owned();
        let at = self.position;
        self.throttles = self.throttles.saturating_add(1);
        if self.intent == Intent::Pause {
            return self.hold(at, cx);
        }
        if self.throttles > THROTTLE_LIMIT {
            log::warn!(
                "playback: {provider} kept turning {} down, waiting for play",
                track.name
            );
            Toasts::about(Outcome::Failed, "toast-still-throttled", provider, cx);
            return self.hold(at, cx);
        }
        let wait = throttle_wait(self.throttles);
        log::warn!(
            "playback: {provider} turned {} down for now, retrying in {}s",
            track.name,
            wait.as_secs()
        );
        if self.throttles == 1 {
            Toasts::about(Outcome::Failed, "toast-throttled", provider, cx);
        }
        self.blocked_until = Some(Instant::now() + wait);
        self.load_from(&track, at, Start::Retry, cx);
    }

    fn unreachable(&mut self, start: Start, cx: &mut Context<Self>) {
        log::warn!("playback: nothing streams while the network is gone");
        if start == Start::Pick {
            Toasts::show(Outcome::Failed, "toast-offline", cx);
        }
    }

    fn gate(&mut self, cx: &mut Context<Self>) {
        let first = self.refused.is_none();
        self.refused = Some(Refusal::SignIn);
        self.track = None;
        self.blocked_until = None;
        let provider = self
            .session
            .read(cx)
            .provider_name()
            .unwrap_or("this provider");
        self.state = PlaybackState::Failed(format!(
            "{provider} only streams to a signed-in listener; nothing will play until you sign in"
        ));
        if first {
            log::warn!(
                "playback: {provider} only streams to a signed-in listener, nothing will play \
                 until you sign in"
            );
        }
        Toasts::about(
            Outcome::Failed,
            "toast-sign-in-to-play",
            provider.to_owned(),
            cx,
        );
        cx.notify();
    }

    fn refuse(&mut self, cx: &mut Context<Self>) {
        let first = self.refused.is_none();
        self.refused = Some(Refusal::Keys);
        self.track = None;
        self.blocked_until = None;
        self.state = PlaybackState::Failed(
            "spotify denied an audio key for this account; nothing will play in this session"
                .to_owned(),
        );
        if first {
            log::error!(
                "playback: spotify denied an audio key for this account; nothing will play in \
                 this session"
            );
        }
        Toasts::show(Outcome::Failed, "toast-keys-refused", cx);
        cx.notify();
    }
}

fn unheard(tracks: &mut Vec<Track>, heard: &HashSet<String>) {
    tracks.retain(|track| {
        track.playable
            && track
                .id
                .as_ref()
                .is_some_and(|id| !heard.contains(id.as_str()))
    });
}

fn song_target(track: &Track) -> Option<Target> {
    track
        .id
        .as_deref()
        .map(|id| Target::Song(SharedString::from(id.to_owned())))
}

fn throttle_wait(throttles: u8) -> Duration {
    let doublings = u32::from(throttles.saturating_sub(1)).min(8);
    THROTTLE_WAIT
        .saturating_mul(1 << doublings)
        .min(THROTTLE_CAP)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{LiveClock, gain};

    #[test]
    fn never_amplifies_past_unity() {
        assert_eq!(gain(1.), 1.);
        for step in 0..=100 {
            assert!(gain(step as f32 / 100.) <= 1.);
        }
    }

    #[test]
    fn silences_a_closed_slider() {
        assert_eq!(gain(0.), 0.);
        assert_eq!(gain(-1.), 0.);
        assert_eq!(gain(2.), 1.);
    }

    #[test]
    fn rises_with_the_slider() {
        let mut last = gain(0.);
        for step in 1..=100 {
            let next = gain(step as f32 / 100.);
            assert!(next > last, "gain fell at {step}");
            last = next;
        }
    }

    #[test]
    fn halves_the_slider_to_the_taper_midpoint() {
        let expected = 10f32.powf(-super::TAPER_DB / 40.);
        assert!((gain(0.5) - expected).abs() < 1e-6);
    }

    #[test]
    fn live_clock_does_not_jump_when_corrected() {
        let began = Instant::now();
        let mut clock = LiveClock {
            base: Duration::from_secs(10),
            since: Some(began),
            correction: 0.,
            settle: 1.,
        };
        let corrected = began + Duration::from_millis(500);
        let before = clock.at(corrected);

        clock.correct_at(Duration::from_secs(10), corrected);

        assert_eq!(clock.at(corrected), before);
    }

    #[test]
    fn live_clock_slews_backward_corrections_without_reversing() {
        let began = Instant::now();
        let corrected = began + Duration::from_secs(1);
        let mut clock = LiveClock {
            base: Duration::from_secs(10),
            since: Some(began),
            correction: 0.,
            settle: 1.,
        };
        clock.correct_at(Duration::from_secs(9), corrected);

        let samples = (0..=30).map(|step| clock.at(corrected + Duration::from_millis(step * 100)));
        let mut previous = Duration::ZERO;
        for sample in samples {
            assert!(sample >= previous);
            previous = sample;
        }
    }
}
