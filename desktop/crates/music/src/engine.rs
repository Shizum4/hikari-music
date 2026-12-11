
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use async_trait::async_trait;
use rodio::Source as _;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::audio::{Chain, Volume};
use crate::blend::{Blend, Gate, equal_power};
use crate::sink::{Cue, Paced, packet, watch_for_output};
use crate::spectrum::Spectrum;
use crate::{PlaybackConfig, PlaybackEvent, PlaybackEvents, Player};

const CHUNK: usize = 4096;
const SCAN: usize = 8;
const TARGET_LUFS: f32 = -14.0;
const REPLAYGAIN_LUFS: f32 = -18.0;
const BOOST_CAP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    pub lufs: f32,
    pub peak: Option<f32>,
}

impl Loudness {
    pub fn replay_gain(gain_db: f32, peak: Option<f32>) -> Self {
        Self {
            lufs: REPLAYGAIN_LUFS - gain_db,
            peak: peak.filter(|peak| *peak > 0.0),
        }
    }
}

#[async_trait]
pub trait Fetch: Send + Sync + 'static {
    type Loaded: Clone + Send + 'static;

    type Source: rodio::Source + Send + 'static;

    fn name(&self) -> &'static str;

    async fn load(&self, id: &str) -> Result<Self::Loaded>;

    fn length(&self, _loaded: &Self::Loaded) -> Option<Duration> {
        None
    }

    fn loudness(&self, _loaded: &Self::Loaded) -> Option<Loudness> {
        None
    }

    fn gated(&self, _error: &anyhow::Error) -> bool {
        false
    }

    async fn downloaded(&self, _loaded: &Self::Loaded) {}

    fn open(&self, id: &str, loaded: &Self::Loaded, at: Duration) -> Option<Self::Source>;

    fn reopen_to_seek(&self) -> bool {
        false
    }
}

pub fn start<F: Fetch>(
    fetch: F,
    config: PlaybackConfig,
) -> (Box<dyn Player>, Box<dyn PlaybackEvents>) {
    let (commands, command_rx) = unbounded_channel();
    let (events, event_rx) = unbounded_channel();
    let spectrum = Spectrum::new();
    let engine_spectrum = spectrum.clone();
    let name = fetch.name();
    let spawned = std::thread::Builder::new()
        .name(format!("{name}-playback"))
        .spawn(move || run(Arc::new(fetch), config, command_rx, events, engine_spectrum));
    if let Err(error) = spawned {
        log::error!("playback: cannot spawn the {name} engine thread: {error}");
    }
    (
        Box::new(Handle { commands, spectrum }),
        Box::new(Events(event_rx)),
    )
}

enum Command {
    Load {
        id: String,
        at: Option<Duration>,
        play: bool,
        seamless: bool,
    },
    Preload {
        id: String,
        segue: bool,
    },
    Play,
    Pause,
    Seek(Duration),
    Gain(f32),
}

enum Job<F: Fetch> {
    Play {
        id: String,
        loaded: F::Loaded,
        at: Duration,
        playing: bool,
    },
    Queue {
        id: String,
        loaded: F::Loaded,
    },
    Stop,
    Resume,
    Pause,
    Seek(Duration),
    Gain(f32),
}

struct Handle {
    commands: UnboundedSender<Command>,
    spectrum: Spectrum,
}

impl Player for Handle {
    fn load(&self, track_id: &str, at: Duration, seamless: bool) -> Result<()> {
        self.commands
            .send(Command::Load {
                id: track_id.to_owned(),
                at: (!at.is_zero()).then_some(at),
                play: true,
                seamless,
            })
            .context("cannot reach the playback engine")
    }

    fn load_paused_at(&self, track_id: &str, at: Duration) -> Result<()> {
        self.commands
            .send(Command::Load {
                id: track_id.to_owned(),
                at: Some(at),
                play: false,
                seamless: false,
            })
            .context("cannot reach the playback engine")
    }

    fn preload(&self, track_id: &str, segue: bool) -> Result<()> {
        self.commands
            .send(Command::Preload {
                id: track_id.to_owned(),
                segue,
            })
            .context("cannot reach the playback engine")
    }

    fn play(&self) {
        self.commands.send(Command::Play).ok();
    }

    fn pause(&self) {
        self.commands.send(Command::Pause).ok();
    }

    fn seek(&self, position: Duration) {
        self.commands.send(Command::Seek(position)).ok();
    }

    fn set_gain(&self, gain: f32) {
        self.commands.send(Command::Gain(gain)).ok();
    }

    fn spectrum(&self) -> Option<Spectrum> {
        Some(self.spectrum.clone())
    }
}

struct Events(UnboundedReceiver<PlaybackEvent>);

#[async_trait]
impl PlaybackEvents for Events {
    async fn next(&mut self) -> Option<PlaybackEvent> {
        self.0.recv().await
    }
}

struct Fetched<F: Fetch> {
    epoch: u64,
    id: String,
    segue: bool,
    result: Result<F::Loaded>,
}

struct Joined {
    ended: String,
    next: Option<String>,
}

fn settle(current: &mut Option<String>, join: Joined) {
    if current.as_deref() == Some(join.ended.as_str()) {
        *current = join.next;
    }
}

fn run<F: Fetch>(
    fetch: Arc<F>,
    config: PlaybackConfig,
    commands: UnboundedReceiver<Command>,
    events: UnboundedSender<PlaybackEvent>,
    spectrum: Spectrum,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error!("playback: cannot build the engine runtime: {error}");
            return;
        }
    };
    runtime.block_on(engine_loop(fetch, config, commands, events, spectrum));
}

async fn engine_loop<F: Fetch>(
    fetch: Arc<F>,
    config: PlaybackConfig,
    mut commands: UnboundedReceiver<Command>,
    events: UnboundedSender<PlaybackEvent>,
    spectrum: Spectrum,
) {
    let (cue, mut written) = Cue::new();
    let (changed, mut gone) = unbounded_channel();
    let chain = Chain {
        volume: Volume::new(config.gain),
        equalizer: config.equalizer.clone(),
        spectrum,
    };
    let (jobs, job_rx) = channel::<Job<F>>();
    let (joins, mut joined) = unbounded_channel::<Joined>();

    let audio_cue = cue.clone();
    let audio_events = events.clone();
    let audio_fetch = fetch.clone();
    let interval = config.position_interval;
    let normalisation = config.normalisation;
    let blend = config.blend.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("{}-audio", fetch.name()))
        .spawn(move || {
            audio_loop(
                audio_fetch,
                job_rx,
                audio_cue,
                chain,
                changed,
                joins,
                audio_events,
                interval,
                normalisation,
                blend,
            )
        });
    if let Err(error) = spawned {
        log::error!("playback: cannot spawn the audio thread: {error}");
        return;
    }

    let mut announcing: Option<PlaybackEvent> = None;
    let mut epoch = 0u64;
    let mut awaited: Option<u64> = None;
    let mut inflight: Option<tokio::task::AbortHandle> = None;
    let mut ahead: Option<(String, F::Loaded)> = None;
    let mut current: Option<String> = None;
    let mut segued: Option<String> = None;
    let mut waiting: Option<(String, F::Loaded)> = None;
    let mut wanted = false;
    let mut hold = Duration::ZERO;
    let (fetched, mut arrivals) = unbounded_channel::<Fetched<F>>();
    let mut watching: Option<tokio::task::AbortHandle> = None;
    let (downloads, mut downloaded) = unbounded_channel::<String>();

    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { break };
                match command {
                    Command::Load { id, at, play, seamless } => {
                        let joined = segued.as_deref() == Some(id.as_str());
                        if seamless
                            && at.is_none()
                            && (current.as_deref() == Some(id.as_str()) || joined)
                        {
                            if joined {
                                current = segued.take();
                                watch_ahead(&fetch, &current, &ahead, &downloads, &mut watching);
                            }
                            jobs.send(Job::Resume).ok();
                            continue;
                        }
                        segued = None;
                        waiting = None;
                        epoch += 1;
                        if let Some(handle) = inflight.take() {
                            handle.abort();
                        }
                        cue.clear();
                        jobs.send(Job::Stop).ok();
                        if let Some(handle) = watching.take() {
                            handle.abort();
                        }
                        current = Some(id.clone());
                        let position = at.unwrap_or_default();
                        hold = position;
                        wanted = play;
                        events.send(PlaybackEvent::Loading {
                            id: Some(id.clone()),
                            at: position,
                        }).ok();
                        announcing = Some(match play {
                            true => PlaybackEvent::Playing { id: Some(id.clone()), at: position },
                            false => PlaybackEvent::Paused { id: Some(id.clone()), at: position },
                        });

                        let held = ahead
                            .take_if(|(cached, _)| *cached == id)
                            .map(|(_, loaded)| loaded);
                        match held {
                            Some(loaded) => {
                                announce_length(&events, &id, fetch.length(&loaded));
                                watching = Some(watch(&fetch, &id, &loaded, &downloads));
                                jobs.send(Job::Play {
                                    id,
                                    loaded,
                                    at: position,
                                    playing: wanted,
                                }).ok();
                                queue_segue(&jobs, &mut waiting);
                            }
                            None => {
                                ahead = None;
                                awaited = Some(epoch);
                                inflight = Some(spawn(&fetch, id, epoch, false, &fetched));
                            }
                        }
                    }
                    Command::Preload { id, segue } => {
                        if current.is_none() || current.as_deref() == Some(id.as_str()) {
                            continue;
                        }
                        let held = ahead
                            .as_ref()
                            .filter(|(cached, _)| *cached == id)
                            .map(|(_, loaded)| loaded.clone());
                        match held {
                            Some(loaded) => {
                                if !segue || segued.as_deref() == Some(id.as_str()) {
                                    continue;
                                }
                                segued = Some(id.clone());
                                match awaited {
                                    Some(_) => waiting = Some((id, loaded)),
                                    None => {
                                        jobs.send(Job::Queue { id, loaded }).ok();
                                    }
                                }
                            }
                            None => {
                                spawn(&fetch, id, epoch, segue, &fetched);
                            }
                        }
                    }
                    Command::Play => {
                        wanted = true;
                        announcing = announcing.map(playing_now);
                        jobs.send(Job::Resume).ok();
                    }
                    Command::Pause => {
                        wanted = false;
                        announcing = announcing.map(paused_now);
                        jobs.send(Job::Pause).ok();
                    }
                    Command::Seek(position) => {
                        let Some(id) = current.clone() else { continue };
                        if awaited.is_some() {
                            hold = position;
                            announcing = announcing.map(|event| moved(event, position));
                            continue;
                        }
                        cue.clear();
                        announcing = Some(PlaybackEvent::Seeked {
                            id: Some(id),
                            at: position,
                        });
                        jobs.send(Job::Seek(position)).ok();
                    }
                    Command::Gain(level) => {
                        jobs.send(Job::Gain(level)).ok();
                    }
                }
            }
            arrival = arrivals.recv() => {
                let Some(Fetched { epoch: at, id, segue, result }) = arrival else { break };
                if at != epoch {
                    continue;
                }
                let loaded = match result {
                    Ok(loaded) => loaded,
                    Err(error) => {
                        log::warn!("playback: cannot load {id}: {error:#}");
                        if awaited == Some(at) {
                            awaited = None;
                            inflight = None;
                            announcing = None;
                            let refusal = match fetch.gated(&error) {
                                true => PlaybackEvent::Gated,
                                false => PlaybackEvent::Unavailable { id: Some(id) },
                            };
                            events.send(refusal).ok();
                        }
                        continue;
                    }
                };
                if awaited == Some(at) && current.as_deref() == Some(id.as_str()) {
                    awaited = None;
                    inflight = None;
                    announce_length(&events, &id, fetch.length(&loaded));
                    watching = Some(watch(&fetch, &id, &loaded, &downloads));
                    jobs.send(Job::Play {
                        id,
                        loaded,
                        at: hold,
                        playing: wanted,
                    }).ok();
                    queue_segue(&jobs, &mut waiting);
                    continue;
                }
                if segue {
                    segued = Some(id.clone());
                    let held = (id.clone(), loaded.clone());
                    match awaited {
                        Some(_) => waiting = Some(held),
                        None => {
                            let (id, loaded) = held;
                            jobs.send(Job::Queue { id, loaded }).ok();
                        }
                    }
                }
                ahead = Some((id, loaded));
            }
            heard = written.recv() => {
                if heard.is_none() {
                    break;
                }
                if let Some(event) = announcing.take() {
                    events.send(event).ok();
                }
            }
            join = joined.recv() => {
                let Some(join) = join else { break };
                let before = current.clone();
                settle(&mut current, join);
                if current != before {
                    watch_ahead(&fetch, &current, &ahead, &downloads, &mut watching);
                }
            }
            done = downloaded.recv() => {
                let Some(id) = done else { break };
                if current.as_deref() == Some(id.as_str()) {
                    events.send(PlaybackEvent::Downloaded { id: Some(id) }).ok();
                }
            }
            lost = gone.recv() => {
                if lost.is_some() {
                    events.send(PlaybackEvent::OutputChanged).ok();
                }
                return;
            }
        }
    }
}

fn playing_now(event: PlaybackEvent) -> PlaybackEvent {
    match event {
        PlaybackEvent::Paused { id, at } => PlaybackEvent::Playing { id, at },
        held => held,
    }
}

fn paused_now(event: PlaybackEvent) -> PlaybackEvent {
    match event {
        PlaybackEvent::Playing { id, at } => PlaybackEvent::Paused { id, at },
        held => held,
    }
}

fn moved(event: PlaybackEvent, to: Duration) -> PlaybackEvent {
    match event {
        PlaybackEvent::Playing { id, .. } => PlaybackEvent::Playing { id, at: to },
        PlaybackEvent::Paused { id, .. } => PlaybackEvent::Paused { id, at: to },
        PlaybackEvent::Seeked { id, .. } => PlaybackEvent::Seeked { id, at: to },
        held => held,
    }
}

fn announce_length(events: &UnboundedSender<PlaybackEvent>, id: &str, duration: Option<Duration>) {
    if let Some(duration) = duration {
        events
            .send(PlaybackEvent::Length {
                id: Some(id.to_owned()),
                duration,
            })
            .ok();
    }
}

fn watch<F: Fetch>(
    fetch: &Arc<F>,
    id: &str,
    loaded: &F::Loaded,
    downloads: &UnboundedSender<String>,
) -> tokio::task::AbortHandle {
    let (fetch, id, loaded, downloads) = (
        fetch.clone(),
        id.to_owned(),
        loaded.clone(),
        downloads.clone(),
    );
    tokio::spawn(async move {
        fetch.downloaded(&loaded).await;
        downloads.send(id).ok();
    })
    .abort_handle()
}

fn watch_ahead<F: Fetch>(
    fetch: &Arc<F>,
    current: &Option<String>,
    ahead: &Option<(String, F::Loaded)>,
    downloads: &UnboundedSender<String>,
    watching: &mut Option<tokio::task::AbortHandle>,
) {
    if let Some(handle) = watching.take() {
        handle.abort();
    }
    let Some(id) = current.as_deref() else {
        return;
    };
    if let Some((_, loaded)) = ahead.as_ref().filter(|(cached, _)| cached == id) {
        *watching = Some(watch(fetch, id, loaded, downloads));
    }
}

fn queue_segue<F: Fetch>(
    jobs: &std::sync::mpsc::Sender<Job<F>>,
    waiting: &mut Option<(String, F::Loaded)>,
) {
    if let Some((id, loaded)) = waiting.take() {
        jobs.send(Job::Queue { id, loaded }).ok();
    }
}

fn spawn<F: Fetch>(
    fetch: &Arc<F>,
    id: String,
    epoch: u64,
    segue: bool,
    fetched: &UnboundedSender<Fetched<F>>,
) -> tokio::task::AbortHandle {
    let fetch = fetch.clone();
    let fetched = fetched.clone();
    tokio::spawn(async move {
        let result = fetch.load(&id).await;
        fetched
            .send(Fetched {
                epoch,
                id,
                segue,
                result,
            })
            .ok();
    })
    .abort_handle()
}

struct Playing<F: Fetch> {
    id: String,
    loaded: F::Loaded,
    source: F::Source,
    channels: u16,
    rate: u32,
    base: Duration,
    offset: u64,
    gain: f32,
    length: Option<Duration>,
    decoded: u64,
    skipped: Arc<AtomicU64>,
    gate: Option<Gate>,
    fade: Option<Fade>,
}

#[derive(Clone, Copy)]
struct Fade {
    done: u64,
    total: u64,
    rising: bool,
}

impl Fade {
    fn step(&mut self) -> f32 {
        let (out, inn) = equal_power(self.done as f32 / self.total.max(1) as f32);
        self.done = (self.done + 1).min(self.total);
        match self.rising {
            true => inn,
            false => out,
        }
    }

    fn finished(&self) -> bool {
        self.done >= self.total
    }
}

impl<F: Fetch> Playing<F> {
    fn open(
        fetch: &F,
        id: &str,
        loaded: F::Loaded,
        at: Duration,
        offset: u64,
        normalise: bool,
        blend: &Blend,
    ) -> Option<Self> {
        let source = fetch.open(id, &loaded, at)?;
        let gain = normalisation(normalise, fetch.loudness(&loaded));
        let rate = source.sample_rate().get();
        Some(Self {
            id: id.to_owned(),
            channels: source.channels().get(),
            rate,
            length: fetch.length(&loaded).or_else(|| source.total_duration()),
            loaded,
            source,
            base: at,
            offset,
            gain,
            decoded: 0,
            skipped: Arc::default(),
            gate: blend.skip_silence().then(|| Gate::new(rate)),
            fade: None,
        })
    }

    fn remaining(&self) -> Option<Duration> {
        let done = self.base + frames_to(self.decoded, self.rate);
        self.length.map(|length| length.saturating_sub(done))
    }

    fn mark(&self) -> Mark {
        Mark {
            id: self.id.clone(),
            channels: self.channels,
            rate: self.rate,
            base: self.base,
            offset: self.offset,
            skipped: self.skipped.clone(),
        }
    }

    fn take(&mut self, frames: usize) -> Option<Vec<f32>> {
        let channels = usize::from(self.channels).max(1);
        let mut samples = Vec::with_capacity(frames * channels);
        let mut frame = Vec::with_capacity(channels);
        let mut read = 0;
        while samples.len() < frames * channels && read < frames * SCAN {
            frame.clear();
            frame.extend(self.source.by_ref().take(channels));
            if frame.len() < channels {
                break;
            }
            read += 1;
            self.decoded += 1;
            if let Some(gate) = &mut self.gate
                && gate.drop(&frame)
            {
                self.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let fade = self.fade.as_mut().map_or(1.0, Fade::step);
            samples.extend(frame.iter().map(|sample| sample * self.gain * fade));
        }
        (read > 0).then_some(samples)
    }

    fn rebase(&mut self, at: Duration) {
        self.base = at;
        self.offset = 0;
        self.decoded = 0;
        self.skipped.store(0, Ordering::Relaxed);
        self.gate = self.gate.map(|_| Gate::new(self.rate));
        self.fade = None;
    }
}

struct Mark {
    id: String,
    channels: u16,
    rate: u32,
    base: Duration,
    offset: u64,
    skipped: Arc<AtomicU64>,
}

impl Mark {
    fn at(&self, cue: &Cue) -> Duration {
        let mine = cue.played().saturating_sub(self.offset);
        let frames = mine / u64::from(self.channels).max(1) + self.skipped.load(Ordering::Relaxed);
        self.base + frames_to(frames, self.rate)
    }
}

struct Join {
    ended: String,
    next: Option<(String, Option<Duration>)>,
    at: u64,
}

#[allow(clippy::too_many_arguments)]
fn audio_loop<F: Fetch>(
    fetch: Arc<F>,
    jobs: Receiver<Job<F>>,
    cue: Cue,
    chain: Chain,
    changed: UnboundedSender<()>,
    joins: UnboundedSender<Joined>,
    events: UnboundedSender<PlaybackEvent>,
    interval: Duration,
    normalise: bool,
    blend: Blend,
) {
    let mut paced = match Paced::open(cue.clone(), chain, changed.clone()) {
        Ok(paced) => paced,
        Err(error) => {
            log::error!("playback: cannot open audio output: {error:#}");
            return watch_for_output(changed);
        }
    };

    let mut current: Option<Playing<F>> = None;
    let mut written = 0u64;
    let mut joining: Option<Join> = None;
    let mut heard: Option<Mark> = None;
    let mut queued: Option<(String, F::Loaded)> = None;
    let mut outgoing: Option<Playing<F>> = None;
    let mut unfadable = false;
    let mut playing = false;
    let mut reported_at = Instant::now();

    loop {
        let refitting = current
            .as_ref()
            .is_some_and(|held| !paced.fits(held.rate) && !paced.drained());
        let idle = current.is_none() || !playing || paced.full() || refitting;
        let job = match idle {
            false => match jobs.try_recv() {
                Ok(job) => Some(job),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            },
            true => match jobs.recv_timeout(Paced::poll()) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };

        if let Some(join) = &joining
            && cue.played() >= join.at
        {
            let Join { ended, next, .. } = joining.take().unwrap_or_else(|| unreachable!());
            events.send(PlaybackEvent::Ended { id: Some(ended) }).ok();
            heard = current.as_ref().map(Playing::mark);
            match next {
                Some((id, duration)) => {
                    announce_length(&events, &id, duration);
                    events
                        .send(PlaybackEvent::Playing {
                            id: Some(id),
                            at: Duration::ZERO,
                        })
                        .ok();
                }
                None => playing = false,
            }
        }

        if playing
            && let Some(mark) = &heard
            && reported_at.elapsed() >= interval
            && !cue.cleared()
        {
            reported_at = Instant::now();
            events
                .send(PlaybackEvent::Position {
                    id: Some(mark.id.clone()),
                    at: mark.at(&cue),
                })
                .ok();
        }

        if let Some(job) = job {
            match job {
                Job::Play {
                    id,
                    loaded,
                    at,
                    playing: start,
                } => {
                    queued = None;
                    joining = None;
                    outgoing = None;
                    written = 0;
                    current = Playing::open(fetch.as_ref(), &id, loaded, at, 0, normalise, &blend);
                    if let Some(held) = &current
                        && paced.fit(held.rate).is_err()
                    {
                        return;
                    }
                    heard = current.as_ref().map(Playing::mark);
                    playing = start && current.is_some();
                    match playing {
                        true if paced.play().is_err() => return,
                        true => {}
                        false => paced.pause(),
                    }
                    match current.is_some() {
                        true => cue.arm(),
                        false => {
                            events
                                .send(PlaybackEvent::Unavailable { id: Some(id) })
                                .ok();
                        }
                    }
                }
                Job::Queue { id, loaded } => {
                    queued = Some((id, loaded));
                    unfadable = false;
                }
                Job::Stop => {
                    current = None;
                    outgoing = None;
                    queued = None;
                    joining = None;
                    heard = None;
                    written = 0;
                    playing = false;
                    paced.pause();
                }
                Job::Resume => {
                    playing = current.is_some();
                    if playing && paced.play().is_err() {
                        return;
                    }
                    if let Some(mark) = &heard {
                        events
                            .send(PlaybackEvent::Playing {
                                id: Some(mark.id.clone()),
                                at: mark.at(&cue),
                            })
                            .ok();
                    }
                }
                Job::Pause => {
                    playing = false;
                    paced.pause();
                    if let Some(mark) = &heard {
                        events
                            .send(PlaybackEvent::Paused {
                                id: Some(mark.id.clone()),
                                at: mark.at(&cue),
                            })
                            .ok();
                    }
                }
                Job::Seek(position) => {
                    let Some(held) = &mut current else { continue };
                    match fetch.reopen_to_seek() {
                        true => {
                            let (id, loaded) = (held.id.clone(), held.loaded.clone());
                            match Playing::open(
                                fetch.as_ref(),
                                &id,
                                loaded,
                                position,
                                0,
                                normalise,
                                &blend,
                            ) {
                                Some(fresh) => current = Some(fresh),
                                None => {
                                    log::warn!("playback: cannot seek {id}");
                                    continue;
                                }
                            }
                        }
                        false => {
                            if let Err(error) = held.source.try_seek(position) {
                                log::warn!("playback: cannot seek {}: {error}", held.id);
                            }
                            held.rebase(position);
                        }
                    }
                    outgoing = None;
                    joining = None;
                    written = 0;
                    heard = current.as_ref().map(Playing::mark);
                    cue.arm();
                }
                Job::Gain(level) => paced.set_volume(level),
            }
            continue;
        }

        let Some(held) = &mut current else { continue };
        if idle {
            continue;
        }
        if paced.fit(held.rate).is_err() {
            return;
        }

        let fade = blend.crossfade();
        if !fade.is_zero()
            && outgoing.is_none()
            && !unfadable
            && let Some(left) = held.remaining().filter(|left| *left <= fade)
            && let Some((id, loaded)) = queued.take()
        {
            let duration = fetch.length(&loaded);
            let next = Playing::open(
                fetch.as_ref(),
                &id,
                loaded.clone(),
                Duration::ZERO,
                written,
                normalise,
                &blend,
            );
            match next {
                Some(mut next) if next.rate == held.rate && next.channels == held.channels => {
                    let span = next.length.map_or(left, |length| left.min(length / 2));
                    let total = (span.as_secs_f64() * f64::from(held.rate)) as u64;
                    next.fade = Some(Fade {
                        done: 0,
                        total,
                        rising: true,
                    });
                    let mut old = current.replace(next).unwrap_or_else(|| unreachable!());
                    old.fade = Some(Fade {
                        done: 0,
                        total,
                        rising: false,
                    });
                    joins
                        .send(Joined {
                            ended: old.id.clone(),
                            next: Some(id.clone()),
                        })
                        .ok();
                    joining = Some(Join {
                        ended: old.id.clone(),
                        next: Some((id, duration)),
                        at: written,
                    });
                    outgoing = Some(old);
                }
                _ => {
                    queued = Some((id, loaded));
                    unfadable = true;
                }
            }
            continue;
        }

        let Some(mut samples) = held.take(CHUNK) else {
            let ended = current.take().map(|held| held.id).unwrap_or_default();
            let next = queued.take().and_then(|(id, loaded)| {
                let duration = fetch.length(&loaded);
                current = Playing::open(
                    fetch.as_ref(),
                    &id,
                    loaded,
                    Duration::ZERO,
                    written,
                    normalise,
                    &blend,
                );
                current.as_ref().map(|_| (id, duration))
            });
            joins
                .send(Joined {
                    ended: ended.clone(),
                    next: next.as_ref().map(|(id, _)| id.clone()),
                })
                .ok();
            joining = Some(Join {
                ended,
                next,
                at: written,
            });
            continue;
        };

        if samples.is_empty() {
            continue;
        }
        if let Some(old) = &mut outgoing {
            mix(&mut samples, old);
            if old.fade.is_none_or(|fade| fade.finished()) {
                outgoing = None;
            }
        }

        let Some(chunk) = packet(&samples, held.channels, held.rate) else {
            continue;
        };
        if paced.write(chunk).is_err() {
            return;
        }
        written += samples.len() as u64;
    }
}

fn mix<F: Fetch>(samples: &mut [f32], old: &mut Playing<F>) {
    let frames = samples.len() / usize::from(old.channels).max(1);
    let tail = match frames {
        0 => None,
        _ => old.take(frames),
    };
    match tail {
        Some(tail) => samples
            .iter_mut()
            .zip(tail)
            .for_each(|(sample, old)| *sample += old),
        None => old.fade = None,
    }
}

fn frames_to(frames: u64, rate: u32) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(rate).max(1.0))
}

fn normalisation(enabled: bool, loudness: Option<Loudness>) -> f32 {
    let Some(loudness) = loudness.filter(|_| enabled) else {
        return 1.0;
    };
    let wanted = 10f32.powf((TARGET_LUFS - loudness.lufs) / 20.0);
    let headroom = loudness
        .peak
        .map_or(1.0, |peak| (1.0 / peak).clamp(1.0, BOOST_CAP));
    wanted.min(headroom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(lufs: f32, peak: Option<f32>) -> Option<Loudness> {
        Some(Loudness { lufs, peak })
    }

    #[test]
    fn normalisation_attenuates_loud_tracks() {
        let factor = normalisation(true, measured(TARGET_LUFS + 6.0, None));
        assert!(factor < 0.51 && factor > 0.49);
    }

    #[test]
    fn normalisation_boosts_only_into_headroom() {
        assert_eq!(normalisation(true, measured(TARGET_LUFS - 3.0, None)), 1.0);
        assert_eq!(
            normalisation(true, measured(TARGET_LUFS - 12.0, Some(0.5))),
            2.0
        );
        assert_eq!(normalisation(false, measured(TARGET_LUFS + 6.0, None)), 1.0);
        assert_eq!(normalisation(true, None), 1.0);
    }

    #[test]
    fn a_join_moves_the_engines_current_track_on() {
        let mut current = Some("one".to_owned());
        settle(
            &mut current,
            Joined {
                ended: "one".to_owned(),
                next: Some("two".to_owned()),
            },
        );
        assert_eq!(current.as_deref(), Some("two"));
    }

    #[test]
    fn a_join_for_a_track_that_is_no_longer_current_is_ignored() {
        let mut current = Some("three".to_owned());
        settle(
            &mut current,
            Joined {
                ended: "one".to_owned(),
                next: Some("two".to_owned()),
            },
        );
        assert_eq!(current.as_deref(), Some("three"));
    }

    #[test]
    fn a_track_that_ends_with_nothing_queued_leaves_no_current() {
        let mut current = Some("one".to_owned());
        settle(
            &mut current,
            Joined {
                ended: "one".to_owned(),
                next: None,
            },
        );
        assert_eq!(current, None);
    }

    #[test]
    fn a_mark_reads_the_position_from_the_samples_heard() {
        let mark = Mark {
            id: "one".to_owned(),
            channels: 2,
            rate: 44_100,
            base: Duration::from_secs(10),
            offset: 0,
            skipped: Arc::default(),
        };
        let (cue, _written) = Cue::new();
        cue.arm();
        assert_eq!(mark.at(&cue), Duration::from_secs(10));
    }
}
