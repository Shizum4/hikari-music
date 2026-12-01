//! Hikari Connect over the hub (docs/SYNC.md): this PC shows up as a device of the current
//! profile, publishes its playback while it plays, obeys commands from the other devices, and
//! lets a view list them, steer whichever one plays, or move playback anywhere.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::{SinkExt as _, StreamExt as _};
use gpui::{Context, Entity, Task};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::Message;

use crate::playback::PlaybackEvent;
use crate::together::hub_socket;
use crate::vault::doc::DocTrack;
use crate::vault::store::{app_track, doc_track};
use crate::{Io, Playback, PlaybackState, Profiles, Queue, Repeat, Vault};

/// The pauses before each reconnect; the last one repeats for as long as the hub is away.
const RETRY: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
/// The most tracks a queue frame may carry, the hub's limit.
const MAX_TRACKS: usize = 500;

/// Whether this PC is connected to the hub.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ConnectLink {
    #[default]
    Connecting,
    Online,
    /// The last try failed, in English; it is retried on its own.
    Failed(String),
}

/// One device signed in to this profile on the hub, this PC included.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConnectDevice {
    pub id: String,
    pub name: String,
    /// `pc`, `phone`, `quest` or `tv`.
    pub kind: String,
    pub version: String,
    #[serde(rename = "canPlay")]
    pub can_play: bool,
    /// Hub ms of its last frame.
    pub seen: u64,
}

/// What the playing device last reported, stamped by the hub: `position` was true at hub
/// time `at`. Use `Connect::position` for where it is now.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RemoteState {
    pub track: DocTrack,
    pub position: u64,
    pub playing: bool,
    /// 0 to 100.
    pub volume: u8,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub at: u64,
    /// The device that plays it.
    pub from: String,
}

/// What a view can ask a device to do.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectCommand {
    Play,
    Pause,
    Seek(Duration),
    Next,
    Previous,
    /// 0.0 to 1.0, like `Playback::set_volume`.
    Volume(f32),
    /// An entry of that device's queue, as `Connect::remote_queue` lists it.
    Index(usize),
    Track(DocTrack),
    Start { tracks: Vec<DocTrack>, index: usize },
    Queue {
        tracks: Vec<DocTrack>,
        next: bool,
    },
}

pub(crate) struct QueueRoute {
    to: String,
    send: UnboundedSender<String>,
}

impl QueueRoute {
    pub(crate) fn start(&self, tracks: &[music::Track], index: usize) -> bool {
        if tracks.get(index).and_then(doc_track).is_none() {
            return false;
        }
        let shareable: Vec<_> = tracks.iter().enumerate()
            .filter_map(|(at, track)| Some((at, doc_track(track)?))).collect();
        let cursor = shareable.iter().position(|(at, _)| *at == index).unwrap();
        let start = cursor.saturating_sub(100);
        let tracks = shareable.into_iter().skip(start).take(MAX_TRACKS).map(|(_, track)| track).collect();
        self.send.send(command_frame(&self.to, &ConnectCommand::Start { tracks, index: cursor - start }).to_string()).is_ok()
    }

    pub(crate) fn enqueue(&self, tracks: &[music::Track], next: bool) -> bool {
        let tracks: Vec<_> = tracks
            .iter()
            .filter_map(doc_track)
            .take(MAX_TRACKS)
            .collect();
        !tracks.is_empty()
            && self
                .send
                .send(command_frame(&self.to, &ConnectCommand::Queue { tracks, next }).to_string())
                .is_ok()
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Incoming {
    Welcome {
        now: u64,
        devices: Vec<ConnectDevice>,
        active: Option<String>,
        state: Option<Box<Incoming>>,
        queue: Option<Box<Incoming>>,
    },
    Devices {
        devices: Vec<ConnectDevice>,
        active: Option<String>,
    },
    State(RemoteState),
    Queue {
        tracks: Vec<DocTrack>,
        index: u64,
        from: String,
    },
    Command {
        from: String,
        action: String,
        position: Option<u64>,
        volume: Option<u8>,
        index: Option<u64>,
        track: Option<DocTrack>,
        tracks: Option<Vec<DocTrack>>,
    },
    Joined {},
    Mode { separate: bool },
    Play {
        state: Box<Incoming>,
        queue: Option<Box<Incoming>>,
    },
    Error {
        error: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Serialize)]
struct Hello<'a> {
    id: &'a str,
    name: &'a str,
    kind: &'a str,
    version: &'a str,
    #[serde(rename = "canPlay")]
    can_play: bool,
}

/// What this PC last published, so an unchanged playback is not sent again.
#[derive(Clone, PartialEq)]
struct Published {
    key: String,
    playing: bool,
    volume: u8,
    shuffle: bool,
    repeat: Repeat,
}

/// Where an entry of the published queue sits in the local one.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    Past(usize),
    Current,
    Upcoming(usize),
}

/// What the socket task tells the entity.
enum Wire {
    Text(String),
    Closed,
}

/// The Hikari Connect client: always connected while the app runs, re-said hello on a profile
/// switch. Read it in a view and call `command` or `transfer`; it notifies on every change.
pub struct Connect {
    playback: Entity<Playback>,
    queue: Entity<Queue>,
    vault: Entity<Vault>,
    io: Io,
    device: String,
    name: String,
    link: ConnectLink,
    devices: Vec<ConnectDevice>,
    active: Option<String>,
    separate: bool,
    state: Option<RemoteState>,
    remote_queue: Option<(String, Vec<DocTrack>, usize)>,
    error: Option<String>,
    /// Hub clock minus this clock, in ms, from the last welcome.
    skew: i64,
    profile: String,
    send: Option<UnboundedSender<String>>,
    task: Option<Task<()>>,
    tries: usize,
    published: Option<Published>,
    /// The `Queue::revision` last published.
    published_queue: Option<u64>,
    /// A transferred state whose track is still loading; it is seeked to once it starts.
    pending: Option<RemoteState>,
}

impl Connect {
    pub fn new(
        playback: Entity<Playback>,
        queue: Entity<Queue>,
        vault: Entity<Vault>,
        profiles: Entity<Profiles>,
        io: Io,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&playback, |this, _, event, cx| this.event(event, cx))
            .detach();
        cx.observe(&playback, |this, _, cx| this.publish(false, cx))
            .detach();
        cx.observe(&queue, |this, _, cx| this.publish(false, cx))
            .detach();
        cx.observe(&profiles, |this, _, cx| {
            if this.vault.update(cx, |vault, cx| vault.sync_id(cx)) != this.profile {
                this.reconnect(cx);
            }
        })
        .detach();
        let mut this = Self {
            playback,
            queue,
            vault,
            io,
            device: device_id(),
            name: device_name(),
            link: ConnectLink::Connecting,
            devices: Vec::new(),
            active: None,
            separate: false,
            state: None,
            remote_queue: None,
            error: None,
            skew: 0,
            profile: String::new(),
            send: None,
            task: None,
            tries: 0,
            published: None,
            published_queue: None,
            pending: None,
        };
        this.connect(cx);
        this
    }

    pub fn link(&self) -> &ConnectLink {
        &self.link
    }

    /// Every device of this profile that is online, this PC included, in the order they came.
    pub fn devices(&self) -> &[ConnectDevice] {
        &self.devices
    }

    /// This PC's device id, to tell it apart in `devices`.
    pub fn this_device(&self) -> &str {
        &self.device
    }

    /// The device that plays for this profile, if any.
    pub fn active(&self) -> Option<&ConnectDevice> {
        let active = self.active.as_deref()?;
        self.devices.iter().find(|device| device.id == active)
    }

    /// Whether this PC is the one playing. Then `Playback` itself is the state to show.
    pub fn active_here(&self) -> bool {
        self.active.as_deref() == Some(self.device.as_str())
    }

    /// The last state another device published. Kept, paused, after that device vanished, so
    /// its song can still be pulled over with `transfer(this_device())`. None while this PC
    /// plays.
    pub fn state(&self) -> Option<&RemoteState> {
        self.state
            .as_ref()
            .filter(|_| !self.active_here() && !self.separate)
    }

    /// Where the remote state's track is now, by the hub clock.
    pub fn position(&self) -> Option<Duration> {
        self.state()
            .map(|state| Duration::from_millis(due(state, self.hub_now())))
    }

    /// The playing device's queue and the index of its current track.
    pub fn remote_queue(&self) -> Option<(&[DocTrack], usize)> {
        let (from, tracks, index) = self
            .remote_queue
            .as_ref()
            .filter(|_| !self.active_here() && !self.separate)?;
        if self.state().is_some_and(|state| &state.from != from) {
            return None;
        }
        Some((tracks, *index))
    }

    /// The hub's last refusal, such as "That device is not connected", in English.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Asks device `to` to act. A command for this PC is applied straight away.
    pub fn command(&mut self, to: &str, command: ConnectCommand, cx: &mut Context<Self>) {
        if to == self.device {
            return self.apply(command, cx);
        }
        self.say(command_frame(to, &command));
    }

    /// Moves playback to device `to`, this PC included: it starts the playing device's queue
    /// where it is, and the old device pauses once the new one plays.
    pub fn transfer(&mut self, to: &str, cx: &mut Context<Self>) {
        self.error = None;
        if self.separate {
            self.publish_local(true, true, cx);
            self.say(json!({"type": "transfer", "to": to, "local": true}));
        } else {
            self.say(json!({"type": "transfer", "to": to}));
        }
        cx.notify();
    }

    pub fn separate(&self) -> bool {
        self.separate
    }

    pub fn toggle_separate(&mut self, cx: &mut Context<Self>) {
        if self.link != ConnectLink::Online {
            return;
        }
        if self.separate {
            self.publish_local(true, true, cx);
        }
        self.say(json!({"type": "mode", "separate": !self.separate, "group": true}));
    }

    fn update_mode(&mut self, separate: bool, cx: &mut Context<Self>) {
        self.separate = separate;
        self.error = None;
        self.published = None;
        self.published_queue = None;
        self.route_queue(cx);
        if separate {
            self.publish_local(true, true, cx);
        }
    }

    fn discard_local(&mut self, cx: &mut Context<Self>) {
        self.playback
            .update(cx, |playback, cx| playback.discard_queue(cx));
    }

    fn route_queue(&self, cx: &mut Context<Self>) {
        let route = (self.link == ConnectLink::Online && !self.separate)
            .then(|| {
                let to = self.active()?.id.clone();
                (to != self.device).then_some(QueueRoute {
                    to,
                    send: self.send.clone()?,
                })
            })
            .flatten();
        self.playback
            .update(cx, |playback, _| playback.connect_queue_route = route);
    }

    fn say(&self, frame: Value) {
        if let Some(send) = &self.send {
            send.send(frame.to_string()).ok();
        }
    }

    fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.say(json!({"type": "leave"}));
        self.send = None;
        self.tries = 0;
        self.connect(cx);
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        self.profile = self.vault.update(cx, |vault, cx| vault.sync_id(cx));
        let hello = json!({
            "type": "hello",
            "profile": self.profile,
            "device": Hello {
                id: &self.device,
                name: &self.name,
                kind: "pc",
                version: env!("CARGO_PKG_VERSION"),
                can_play: true,
            },
        });
        let (send, outgoing) = unbounded_channel::<String>();
        let (wire, mut incoming) = unbounded_channel::<Wire>();
        send.send(hello.to_string()).ok();
        self.send = Some(send);
        self.devices.clear();
        self.active = None;
        self.state = None;
        self.remote_queue = None;
        self.error = None;
        self.pending = None;
        self.published = None;
        self.published_queue = None;
        if self.link == ConnectLink::Online {
            self.link = ConnectLink::Connecting;
        }
        self.route_queue(cx);
        cx.notify();

        let socket = self
            .io
            .spawn(run(hub_socket("/api/connect"), outgoing, wire));
        self.task = Some(cx.spawn(async move |this, cx| {
            while let Some(message) = incoming.recv().await {
                let gone = this.update(cx, |this, cx| match message {
                    Wire::Text(text) => this.remote(&text, cx),
                    Wire::Closed => this.closed(cx),
                });
                if gone.is_err() {
                    break;
                }
            }
            socket.abort();
        }));
    }

    /// The socket closed: try again after a pause, for as long as the app runs.
    fn closed(&mut self, cx: &mut Context<Self>) {
        self.send = None;
        if self.link == ConnectLink::Online || self.link == ConnectLink::Connecting {
            self.link = ConnectLink::Failed("The hub is not reachable".into());
        }
        self.devices.clear();
        self.active = None;
        self.route_queue(cx);
        let after = RETRY[self.tries.min(RETRY.len() - 1)];
        self.tries += 1;
        self.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |this, cx| this.connect(cx)).ok();
        }));
        cx.notify();
    }

    fn remote(&mut self, text: &str, cx: &mut Context<Self>) {
        match serde_json::from_str::<Incoming>(text) {
            Ok(frame) => self.frame(frame, cx),
            Err(error) => log::warn!("connect: unreadable frame: {error}"),
        }
        cx.notify();
    }

    fn frame(&mut self, frame: Incoming, cx: &mut Context<Self>) {
        match frame {
            Incoming::Welcome {
                now,
                devices,
                active,
                state,
                queue,
            } => {
                self.skew = now as i64 - unix_ms() as i64;
                self.tries = 0;
                self.link = ConnectLink::Online;
                self.devices = devices;
                self.active = active;
                for frame in [queue, state].into_iter().flatten() {
                    self.frame(*frame, cx);
                }
                self.route_queue(cx);
                if self.separate {
                    self.update_mode(false, cx);
                }
                if self.active.is_none() || self.active_here() {
                    self.publish(true, cx);
                }
            }
            Incoming::Devices { devices, active } => {
                let claimed = active != self.active && active.as_deref() == Some(&self.device);
                self.devices = devices;
                self.active = active;
                self.route_queue(cx);
                // a pause made while the claim was in flight was skipped, so resend now
                if claimed {
                    self.publish(true, cx);
                }
            }
            Incoming::State(state) => {
                if state.from != self.device {
                    self.state = Some(state);
                }
            }
            Incoming::Queue {
                tracks,
                index,
                from,
            } => {
                if from != self.device {
                    self.remote_queue = Some((from, tracks, index as usize));
                }
            }
            Incoming::Command {
                from,
                action,
                position,
                volume,
                index,
                track,
                tracks,
            } => {
                if self.separate {
                    return;
                }
                let command = match action.as_str() {
                    "play" => Some(ConnectCommand::Play),
                    "pause" => Some(ConnectCommand::Pause),
                    "next" => Some(ConnectCommand::Next),
                    "previous" => Some(ConnectCommand::Previous),
                    "seek" => position.map(|ms| ConnectCommand::Seek(Duration::from_millis(ms))),
                    "volume" => volume.map(|v| ConnectCommand::Volume(f32::from(v) / 100.)),
                    "index" => index.map(|i| ConnectCommand::Index(i as usize)),
                    "track" => track.map(|track| {
                        let index = index.unwrap_or_default() as usize;
                        match tracks {
                            Some(tracks) if tracks.get(index).is_some_and(|selected| selected.key() == track.key()) => {
                                ConnectCommand::Start { tracks, index }
                            }
                            _ => ConnectCommand::Track(track),
                        }
                    }),
                    "add" | "playnext" => tracks.map(|tracks| ConnectCommand::Queue {
                        tracks,
                        next: action == "playnext",
                    }),
                    _ => None,
                };
                log::info!("connect: {from} asks {action}");
                if let Some(command) = command {
                    self.apply(command, cx);
                }
            }
            Incoming::Joined {} => {
                self.discard_local(cx);
                self.update_mode(false, cx);
            }
            Incoming::Mode { separate } => self.update_mode(separate, cx),
            Incoming::Play { state, queue, .. } => {
                let Incoming::State(state) = *state else {
                    return;
                };
                let queue = queue.and_then(|queue| match *queue {
                    Incoming::Queue { tracks, index, .. } => Some((tracks, index as usize)),
                    _ => None,
                });
                if self.separate {
                    self.update_mode(false, cx);
                }
                self.published = None;
                self.published_queue = None;
                self.take_over(state, queue, cx);
            }
            Incoming::Error { error } => {
                log::warn!("connect: hub said {error}");
                self.error = Some(error);
            }
            Incoming::Other => {}
        }
    }

    /// Plays a transferred state here: its queue from its track, at its position once loaded.
    fn take_over(
        &mut self,
        state: RemoteState,
        queue: Option<(Vec<DocTrack>, usize)>,
        cx: &mut Context<Self>,
    ) {
        let key = state.track.key();
        let (tracks, index) = match queue {
            Some((tracks, index)) if tracks.get(index).is_some_and(|t| t.key() == key) => {
                (tracks, index)
            }
            Some((tracks, _)) => match tracks.iter().position(|t| t.key() == key) {
                Some(index) => (tracks, index),
                None => (vec![state.track.clone()], 0),
            },
            None => (vec![state.track.clone()], 0),
        };
        let repeat = state.repeat;
        self.pending = Some(state);
        self.playback.update(cx, |playback, cx| {
            playback.set_repeat(repeat, cx);
            playback.start_transferred(tracks.iter().map(app_track).collect(), index, cx);
        });
    }

    fn apply(&mut self, command: ConnectCommand, cx: &mut Context<Self>) {
        let slot = match &command {
            ConnectCommand::Index(index) => shared_slots(self.queue.read(cx)).get(*index).copied(),
            _ => None,
        };
        self.playback.update(cx, |playback, cx| match command {
            ConnectCommand::Play => playback.resume(cx),
            ConnectCommand::Pause => playback.pause(cx),
            ConnectCommand::Seek(at) => playback.seek(at, cx),
            ConnectCommand::Next => playback.next(cx),
            ConnectCommand::Previous => playback.previous(cx),
            ConnectCommand::Volume(level) => playback.set_volume(level, cx),
            ConnectCommand::Track(track) => playback.play_remote(&app_track(&track), cx),
            ConnectCommand::Start { tracks, index } => {
                playback.start_transferred(tracks.iter().map(app_track).collect(), index, cx);
            }
            ConnectCommand::Queue { tracks, next } => {
                playback.receive_shared_tracks(tracks.iter().map(app_track).collect(), next, cx);
            }
            ConnectCommand::Index(_) => match slot {
                Some(Slot::Past(index)) => playback.play_past(index, cx),
                Some(Slot::Current) => playback.seek(Duration::ZERO, cx),
                Some(Slot::Upcoming(index)) => playback.play_upcoming(index, cx),
                None => {}
            },
        });
    }

    fn event(&mut self, event: &PlaybackEvent, cx: &mut Context<Self>) {
        match event {
            PlaybackEvent::StartedPlayback => {
                if let Some(pending) = self.pending.take() {
                    let current = self.playback.read(cx).track().and_then(doc_track);
                    if current.map(|track| track.key()) == Some(pending.track.key()) {
                        let at = Duration::from_millis(due(&pending, self.hub_now()));
                        self.playback
                            .update(cx, |playback, cx| playback.seek(at, cx));
                    }
                }
            }
            PlaybackEvent::Seeked => self.publish(true, cx),
            _ => {}
        }
    }

    /// Sends this PC's queue and state while it plays or is the active device. `force` resends
    /// an unchanged state, after a seek or a reconnect.
    fn publish(&mut self, force: bool, cx: &mut Context<Self>) {
        self.publish_local(force, self.separate, cx);
    }

    fn publish_local(&mut self, force: bool, for_move: bool, cx: &mut Context<Self>) -> bool {
        if self.send.is_none() || self.link != ConnectLink::Online {
            return false;
        }
        let playback = self.playback.read(cx);
        let Some(track) = playback.track().and_then(doc_track) else {
            return false;
        };
        let queue = self.queue.read(cx);
        let now = Published {
            key: track.key(),
            playing: playback.wants_playing() && *playback.state() != PlaybackState::Paused,
            volume: (playback.volume() * 100.).round().clamp(0., 100.) as u8,
            shuffle: queue.shuffle(),
            repeat: playback.repeat(),
        };
        // During a transfer the hub pauses the source as soon as it sees the target playing.
        if !for_move
            && !self.active_here()
            && (!now.playing || *playback.state() != PlaybackState::Playing)
        {
            return false;
        }
        let position = (playback.live_position().as_millis() as u64).min(86_400_000);

        if force || self.published_queue != Some(queue.revision()) {
            self.published_queue = Some(queue.revision());
            let entries = shared_slots(queue);
            let index = entries.iter().position(|slot| *slot == Slot::Current);
            let past: Vec<_> = queue.past().collect();
            let upcoming: Vec<_> = queue.upcoming().collect();
            let tracks: Vec<_> = entries
                .iter()
                .filter_map(|slot| match slot {
                    Slot::Past(i) => doc_track(past[*i]),
                    Slot::Current => Some(track.clone()),
                    Slot::Upcoming(i) => doc_track(upcoming[*i]),
                })
                .collect();
            if let Some(index) = index {
                self.say(json!({"type": "queue", "tracks": tracks, "index": index}));
            }
        }
        if !force && self.published.as_ref() == Some(&now) {
            return true;
        }
        self.say(json!({
            "type": "state",
            "track": track,
            "position": position,
            "playing": now.playing,
            "volume": now.volume,
            "shuffle": now.shuffle,
            "repeat": now.repeat,
        }));
        self.published = Some(now);
        true
    }

    fn hub_now(&self) -> u64 {
        (unix_ms() as i64 + self.skew).max(0) as u64
    }
}

/// The frame that asks device `to` for `command`.
fn command_frame(to: &str, command: &ConnectCommand) -> Value {
    if let ConnectCommand::Start { tracks, index } = command {
        return json!({"type": "command", "to": to, "action": "track",
            "track": tracks[*index], "tracks": tracks, "index": index});
    }
    let (action, field) = match command {
        ConnectCommand::Play => ("play", None),
        ConnectCommand::Pause => ("pause", None),
        ConnectCommand::Next => ("next", None),
        ConnectCommand::Previous => ("previous", None),
        ConnectCommand::Seek(at) => (
            "seek",
            Some(("position", json!((at.as_millis() as u64).min(86_400_000)))),
        ),
        ConnectCommand::Volume(level) => (
            "volume",
            Some((
                "volume",
                json!((level * 100.).round().clamp(0., 100.) as u8),
            )),
        ),
        ConnectCommand::Index(index) => ("index", Some(("index", json!(index)))),
        ConnectCommand::Track(track) => ("track", Some(("track", json!(track)))),
        ConnectCommand::Start { .. } => unreachable!(),
        ConnectCommand::Queue { tracks, next } => (
            if *next { "playnext" } else { "add" },
            Some(("tracks", json!(tracks))),
        ),
    };
    let mut frame = json!({"type": "command", "to": to, "action": action});
    if let Some((key, value)) = field {
        frame[key] = value;
    }
    frame
}

fn shared_slots(queue: &Queue) -> Vec<Slot> {
    slots(
        &queue
            .past()
            .map(|track| doc_track(track).is_some())
            .collect::<Vec<_>>(),
        queue.current().map(|track| doc_track(track).is_some()),
        &queue
            .upcoming()
            .map(|track| doc_track(track).is_some())
            .collect::<Vec<_>>(),
    )
}

/// Maps the published queue (only tracks with a protocol form) back to the local one.
fn slots(past: &[bool], current: Option<bool>, upcoming: &[bool]) -> Vec<Slot> {
    let past = past
        .iter()
        .enumerate()
        .filter(|(_, shared)| **shared)
        .map(|(index, _)| Slot::Past(index))
        .collect::<Vec<_>>();
    let start = past.len().saturating_sub(100);
    let current = current.filter(|shared| *shared).map(|_| Slot::Current);
    let upcoming = upcoming
        .iter()
        .enumerate()
        .filter(|(_, shared)| **shared)
        .map(|(index, _)| Slot::Upcoming(index));
    past.into_iter()
        .skip(start)
        .chain(current)
        .chain(upcoming)
        .take(MAX_TRACKS)
        .collect()
}

/// Where a state says the track is at hub time `now`, in ms.
fn due(state: &RemoteState, now: u64) -> u64 {
    match state.playing {
        true => state.position + now.saturating_sub(state.at),
        false => state.position,
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// This install's device id, made once and kept in `~/.local/state/hikari-music/connect-device`.
fn device_id() -> String {
    let path = device_file();
    let valid = |id: &str| {
        (8..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if let Some(id) = std::fs::read_to_string(&path)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|id| valid(id))
    {
        return id;
    }
    let id = format!("pc{:016x}", fastrand::u64(..));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    if let Err(error) = std::fs::write(&path, &id) {
        log::warn!("connect: cannot keep the device id: {error}");
    }
    id
}

fn device_file() -> PathBuf {
    dirs::state_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music")
        .join("connect-device")
}

/// The machine's host name, which is what Shizu calls the PC.
fn device_name() -> String {
    let name = std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "PC".into());
    name.chars().take(30).collect()
}

/// The socket itself, on tokio: sends what `outgoing` hands it and forwards every text frame.
async fn run(url: String, mut outgoing: UnboundedReceiver<String>, wire: UnboundedSender<Wire>) {
    let socket = match tokio_tungstenite::connect_async(url.as_str()).await {
        Ok((socket, _)) => socket,
        Err(error) => {
            log::debug!("connect: cannot reach {url}: {error}");
            wire.send(Wire::Closed).ok();
            return;
        }
    };
    let (mut sink, mut stream) = socket.split();
    loop {
        tokio::select! {
            text = outgoing.recv() => {
                let Some(text) = text else { break };
                if sink.send(Message::text(text)).await.is_err() {
                    break;
                }
            }
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    wire.send(Wire::Text(text.to_string())).ok();
                }
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    }
    wire.send(Wire::Closed).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!(
                "../../../../protocol/fixtures/valid/connect.",
                $name,
                ".json"
            ))
        };
    }

    fn parse(text: &str) -> Incoming {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn hub_fixtures_parse() {
        let Incoming::Welcome {
            devices,
            active,
            state,
            queue,
            ..
        } = parse(fixture!("welcome"))
        else {
            panic!("not a welcome")
        };
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].kind, "phone");
        assert_eq!(active.as_deref(), Some("ph0123456789abcd"));
        assert!(matches!(state.as_deref(), Some(Incoming::State(s)) if s.repeat == Repeat::Off));
        assert!(
            matches!(queue.as_deref(), Some(Incoming::Queue { tracks, .. }) if tracks.len() == 3)
        );
        assert!(matches!(
            parse(fixture!("welcome-alone")),
            Incoming::Welcome { state: None, .. }
        ));
        assert!(matches!(
            parse(fixture!("devices")),
            Incoming::Devices { .. }
        ));
        assert!(matches!(parse(fixture!("state-hub")), Incoming::State(_)));
        assert!(matches!(
            parse(fixture!("queue-hub")),
            Incoming::Queue { .. }
        ));
        assert!(matches!(
            parse(fixture!("command-hub")),
            Incoming::Command {
                position: Some(90000),
                ..
            }
        ));
        assert!(matches!(parse(fixture!("play")), Incoming::Play { .. }));
        assert!(matches!(parse(fixture!("error")), Incoming::Error { .. }));
    }

    #[test]
    fn commands_are_the_fixture_frames() {
        let to = "ph0123456789abcd";
        let file = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        assert_eq!(
            command_frame(to, &ConnectCommand::Pause),
            file(fixture!("command-pause"))
        );
        assert_eq!(
            command_frame(to, &ConnectCommand::Seek(Duration::from_secs(90))),
            file(fixture!("command-seek"))
        );
        assert_eq!(
            command_frame(to, &ConnectCommand::Volume(0.35)),
            file(fixture!("command-volume"))
        );
        assert_eq!(
            command_frame(to, &ConnectCommand::Index(2)),
            file(fixture!("command-index"))
        );
        let Value::Object(track) = file(fixture!("command-track")) else {
            panic!()
        };
        let track = serde_json::from_value(track["track"].clone()).unwrap();
        assert_eq!(
            command_frame(to, &ConnectCommand::Track(track))["track"]["id"],
            "kJQP7kiw5Fk"
        );
    }

    #[test]
    fn published_queue_indices_map_back_to_the_local_queue() {
        // a local file (false) has no protocol form, so it is left out of the published queue
        let slots = slots(&[true, false, true], Some(true), &[false, true]);
        assert_eq!(
            slots,
            [
                Slot::Past(0),
                Slot::Past(2),
                Slot::Current,
                Slot::Upcoming(1)
            ]
        );
    }

    #[test]
    fn a_playing_state_moves_on_with_the_hub_clock() {
        let Incoming::State(mut state) = parse(fixture!("state-hub")) else {
            panic!()
        };
        assert_eq!(due(&state, state.at + 3_000), 64_250);
        state.playing = false;
        assert_eq!(due(&state, state.at + 3_000), 61_250);
    }
}
