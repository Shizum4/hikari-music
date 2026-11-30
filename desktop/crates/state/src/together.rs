//! Listen Together over the hub: one WebSocket room (docs/SYNC.md), the members in it, and
//! playback kept in step with whatever anyone in the room plays, pauses, seeks or queues.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::{SinkExt as _, StreamExt as _};
use gpui::{Context, Entity, Task};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::Message;

use crate::playback::PlaybackEvent;
use crate::vault::doc::DocTrack;
use crate::vault::store::{app_track, doc_track};
use crate::{Io, Playback, PlaybackState, Profiles, Queue};

/// Where the hub listens when nothing else is said: this PC runs it.
const HUB: &str = "http://127.0.0.1:8797";
/// How far the sound may drift from the room before it is seeked back in step.
const DRIFT: Duration = Duration::from_millis(1500);
/// The pauses before each try to rejoin after the socket dropped.
const REJOIN: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];
/// The most tracks a queue frame may carry, the hub's limit.
const MAX_TRACKS: usize = 500;

/// Where the room stands, for the panel to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Room {
    #[default]
    Out,
    Joining,
    In {
        code: String,
        members: Vec<String>,
    },
    /// The hub refused or could not be reached; the reason is the hub's, in English.
    Failed(String),
}

/// One room state as the hub stamps it: what plays, where it was at hub time `at`, and who
/// set it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Shared {
    track: DocTrack,
    position: u64,
    playing: bool,
    at: u64,
    #[serde(default)]
    by: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Incoming {
    Welcome {
        room: String,
        member: String,
        now: u64,
        members: Vec<String>,
        state: Option<Box<Incoming>>,
        queue: Option<Box<Incoming>>,
    },
    State(Shared),
    Queue {
        tracks: Vec<DocTrack>,
        index: u64,
    },
    Members {
        members: Vec<String>,
    },
    Error {
        error: String,
    },
    /// Chat, which the panel does not show.
    #[serde(other)]
    Other,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Outgoing<'a> {
    Join {
        room: &'a str,
        name: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        member: Option<&'a str>,
    },
    State {
        track: &'a DocTrack,
        position: u64,
        playing: bool,
    },
    Queue {
        tracks: &'a [DocTrack],
        index: usize,
    },
    Leave {},
}

/// What the socket task tells the entity.
enum Wire {
    Frame(Incoming),
    Closed(Option<String>),
}

/// The Listen Together client. Holds at most one room; leaving drops the socket.
pub struct Together {
    playback: Entity<Playback>,
    queue: Entity<Queue>,
    profiles: Entity<Profiles>,
    io: Io,
    room: Room,
    /// The code to rejoin, and the member id the hub gave, after a dropped socket.
    joined: Option<(String, String)>,
    /// Hub clock minus this clock, in ms, from the last welcome.
    skew: i64,
    send: Option<UnboundedSender<String>>,
    task: Option<Task<()>>,
    tries: usize,
    /// The last state this client sent, so the hub's echo of it is not applied back.
    sent: Option<(String, u64, bool)>,
    /// The last state applied from the room, so the playback it causes is not sent back.
    applied: Option<Shared>,
    /// A room state for a track that is still loading, applied once it starts.
    pending: Option<Shared>,
    /// The room's queue, which the next track change from the room plays from.
    shared_queue: Vec<DocTrack>,
    /// The queue as last sent or applied, by key and index, so an unchanged one is not resent.
    last_queue: Option<(Vec<String>, usize)>,
}

impl Together {
    pub fn new(
        playback: Entity<Playback>,
        queue: Entity<Queue>,
        profiles: Entity<Profiles>,
        io: Io,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&playback, |this, _, event, cx| this.local(event, cx))
            .detach();
        cx.observe(&queue, |this, _, cx| this.local_queue(cx))
            .detach();
        Self {
            playback,
            queue,
            profiles,
            io,
            room: Room::Out,
            joined: None,
            skew: 0,
            send: None,
            task: None,
            tries: 0,
            sent: None,
            applied: None,
            pending: None,
            shared_queue: Vec::new(),
            last_queue: None,
        }
    }

    pub fn room(&self) -> &Room {
        &self.room
    }

    /// Opens a new room (`code` empty) or joins the one with that 6-letter code.
    pub fn join(&mut self, code: &str, cx: &mut Context<Self>) {
        let code = code.trim().to_ascii_uppercase();
        self.leave(cx);
        self.tries = 0;
        self.connect(code, None, cx);
    }

    /// Leaves the room, telling the hub so it retires this member.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(send) = self.send.take() {
            send.send(frame(&Outgoing::Leave {})).ok();
        }
        self.task = None;
        self.joined = None;
        self.pending = None;
        self.applied = None;
        self.sent = None;
        self.shared_queue.clear();
        self.last_queue = None;
        self.room = Room::Out;
        cx.notify();
    }

    fn connect(&mut self, code: String, member: Option<String>, cx: &mut Context<Self>) {
        let url = hub_socket("/api/together");
        let name = self.profiles.read(cx).current().name.clone();
        let hello = frame(&Outgoing::Join {
            room: &code,
            name: &name.chars().take(30).collect::<String>(),
            member: member.as_deref(),
        });
        let (send, outgoing) = unbounded_channel::<String>();
        let (wire, mut incoming) = unbounded_channel::<Wire>();
        send.send(hello).ok();
        self.send = Some(send);
        if !matches!(self.room, Room::In { .. }) {
            self.room = Room::Joining;
        }
        cx.notify();

        let socket = self.io.spawn(run(url, outgoing, wire));
        self.task = Some(cx.spawn(async move |this, cx| {
            while let Some(message) = incoming.recv().await {
                let gone = this.update(cx, |this, cx| match message {
                    Wire::Frame(frame) => this.remote(frame, cx),
                    Wire::Closed(reason) => this.closed(reason, cx),
                });
                if gone.is_err() {
                    break;
                }
            }
            socket.abort();
        }));
    }

    /// The socket closed. A room that was joined is rejoined a few times with the same member
    /// id; anything else is reported.
    fn closed(&mut self, reason: Option<String>, cx: &mut Context<Self>) {
        self.send = None;
        let retry = REJOIN.get(self.tries).copied();
        match (self.joined.clone(), retry, reason) {
            (Some((code, member)), Some(after), None) => {
                self.tries += 1;
                log::warn!("together: socket dropped, rejoining {code}");
                self.task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(after).await;
                    this.update(cx, |this, cx| this.connect(code, Some(member), cx))
                        .ok();
                }));
            }
            (_, _, reason) => {
                self.task = None;
                self.joined = None;
                self.room =
                    Room::Failed(reason.unwrap_or_else(|| "The hub is not reachable".into()));
                cx.notify();
            }
        }
    }

    /// A frame from the hub.
    fn remote(&mut self, frame: Incoming, cx: &mut Context<Self>) {
        match frame {
            Incoming::Welcome {
                room,
                member,
                now,
                members,
                state,
                queue,
            } => {
                self.skew = now as i64 - unix_ms() as i64;
                self.tries = 0;
                self.joined = Some((room.clone(), member));
                self.room = Room::In {
                    code: room,
                    members,
                };
                if let Some(queue) = queue {
                    self.remote(*queue, cx);
                }
                match state {
                    Some(state) => self.remote(*state, cx),
                    // a fresh room starts from what this client plays
                    None => {
                        self.send_state(cx);
                        self.last_queue = None;
                        self.local_queue(cx);
                    }
                }
            }
            Incoming::State(shared) => {
                let echo = self.sent.as_ref()
                    == Some(&(shared.track.key(), shared.position, shared.playing));
                if !echo {
                    self.follow(shared, cx);
                }
            }
            Incoming::Queue { tracks, index } => {
                let keys = tracks.iter().map(DocTrack::key).collect();
                self.last_queue = Some((keys, index as usize));
                self.shared_queue = tracks;
            }
            Incoming::Members { members } => {
                if let Room::In { members: shown, .. } = &mut self.room {
                    *shown = members;
                }
            }
            Incoming::Error { error } => {
                log::warn!("together: hub said {error}");
                if !matches!(self.room, Room::In { .. }) {
                    self.room = Room::Failed(error);
                }
            }
            Incoming::Other => {}
        }
        cx.notify();
    }

    /// Brings local playback to the room's state: the same track, playing or not, at the
    /// position the hub clock says it has reached.
    fn follow(&mut self, shared: Shared, cx: &mut Context<Self>) {
        let current = self.playback.read(cx).track().and_then(doc_track);
        if current.as_ref().map(DocTrack::key) != Some(shared.track.key()) {
            let tracks: Vec<_> = self.shared_queue.iter().map(app_track).collect();
            let index = self
                .shared_queue
                .iter()
                .position(|track| track.key() == shared.track.key());
            self.applied = Some(shared.clone());
            self.pending = Some(shared.clone());
            if index.is_none() {
                // a lone track becomes the local queue; that is not a queue change to share
                self.last_queue = Some((vec![shared.track.key()], 0));
            }
            self.playback.update(cx, |playback, cx| match index {
                Some(index) => playback.start(tracks, index, None, cx),
                None => playback.play(&app_track(&shared.track), cx),
            });
            return;
        }
        self.settle(shared, cx);
    }

    /// Matches play or pause and position on the track already loaded.
    fn settle(&mut self, shared: Shared, cx: &mut Context<Self>) {
        let target = Duration::from_millis(due(&shared, self.hub_now()));
        let (playing, at) = {
            let playback = self.playback.read(cx);
            (playback.wants_playing(), playback.live_position())
        };
        self.applied = Some(shared.clone());
        self.playback.update(cx, |playback, cx| {
            if at.abs_diff(target) > DRIFT {
                playback.seek(target, cx);
            }
            match (shared.playing, playing) {
                (true, false) => playback.resume(cx),
                (false, true) => playback.pause(cx),
                _ => {}
            }
        });
    }

    /// Local playback moved. A change the room caused is not sent back; anything else is.
    fn local(&mut self, event: &PlaybackEvent, cx: &mut Context<Self>) {
        if !matches!(self.room, Room::In { .. }) {
            return;
        }
        if matches!(event, PlaybackEvent::StartedPlayback)
            && let Some(pending) = self.pending.take()
        {
            let current = self.playback.read(cx).track().and_then(doc_track);
            if current.map(|track| track.key()) == Some(pending.track.key()) {
                return self.settle(pending, cx);
            }
        }
        if matches!(event, PlaybackEvent::EndedPlayback) {
            return;
        }
        self.send_state(cx);
    }

    fn send_state(&mut self, cx: &mut Context<Self>) {
        let Some(send) = &self.send else { return };
        let playback = self.playback.read(cx);
        let Some(track) = playback.track().and_then(doc_track) else {
            return;
        };
        let playing = playback.wants_playing() && *playback.state() != PlaybackState::Paused;
        let position = playback.live_position().as_millis() as u64;
        if let Some(applied) = &self.applied
            && applied.track.key() == track.key()
            && applied.playing == playing
            && Duration::from_millis(due(applied, self.hub_now()))
                .abs_diff(Duration::from_millis(position))
                <= DRIFT
        {
            return;
        }
        self.applied = None;
        send.send(frame(&Outgoing::State {
            track: &track,
            position,
            playing,
        }))
        .ok();
        self.sent = Some((track.key(), position, playing));
    }

    /// The local queue changed; sends it unless it is the room's own.
    fn local_queue(&mut self, cx: &mut Context<Self>) {
        let Some(send) = &self.send else { return };
        if !matches!(self.room, Room::In { .. }) {
            return;
        }
        let queue = self.queue.read(cx);
        let past = queue.past().filter_map(doc_track).count();
        let tracks: Vec<DocTrack> = queue
            .past()
            .chain(queue.current())
            .chain(queue.upcoming())
            .filter_map(doc_track)
            .take(MAX_TRACKS)
            .collect();
        if tracks.is_empty() {
            return;
        }
        let index = past.min(tracks.len() - 1);
        let shape = (tracks.iter().map(DocTrack::key).collect(), index);
        if self.last_queue.as_ref() == Some(&shape) {
            return;
        }
        send.send(frame(&Outgoing::Queue {
            tracks: &tracks,
            index,
        }))
        .ok();
        self.last_queue = Some(shape);
        self.shared_queue = tracks;
    }

    fn hub_now(&self) -> u64 {
        (unix_ms() as i64 + self.skew).max(0) as u64
    }
}

/// Where a room state says the track is at hub time `now`, in ms.
fn due(shared: &Shared, now: u64) -> u64 {
    match shared.playing {
        true => shared.position + now.saturating_sub(shared.at),
        false => shared.position,
    }
}

/// The WebSocket URL of `path` on the configured hub (`HIKARI_MUSIC_HUB`, else this PC).
pub(crate) fn hub_socket(path: &str) -> String {
    socket_url(
        &std::env::var("HIKARI_MUSIC_HUB").unwrap_or_else(|_| HUB.into()),
        path,
    )
}

/// The WebSocket URL of `path` on a hub address given as `http://host:port`.
fn socket_url(hub: &str, path: &str) -> String {
    let hub = hub.trim().trim_end_matches('/');
    let rest = hub
        .strip_prefix("http://")
        .or_else(|| hub.strip_prefix("ws://"))
        .unwrap_or(hub);
    format!("ws://{rest}{path}")
}

fn frame(outgoing: &Outgoing) -> String {
    serde_json::to_string(outgoing).unwrap_or_default()
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The socket itself, on tokio: sends what `outgoing` hands it, forwards every frame, and says
/// why it closed. A refused join is the reason, so the entity does not rejoin after it.
async fn run(url: String, mut outgoing: UnboundedReceiver<String>, wire: UnboundedSender<Wire>) {
    let (socket, _) = match tokio_tungstenite::connect_async(url.as_str()).await {
        Ok(connected) => connected,
        Err(error) => {
            log::warn!("together: cannot reach {url}: {error}");
            wire.send(Wire::Closed(Some(format!("cannot reach the hub: {error}"))))
                .ok();
            return;
        }
    };
    let (mut sink, mut stream) = socket.split();
    // an error before the welcome means the join was refused, which rejoining cannot fix
    let mut fatal = None;
    let mut welcomed = false;
    loop {
        tokio::select! {
            text = outgoing.recv() => {
                let Some(text) = text else { break };
                if sink.send(Message::text(text)).await.is_err() {
                    break;
                }
            }
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<Incoming>(&text) {
                    Ok(frame) => {
                        match &frame {
                            Incoming::Welcome { .. } => welcomed = true,
                            Incoming::Error { error } if !welcomed => fatal = Some(error.clone()),
                            _ => {}
                        }
                        wire.send(Wire::Frame(frame)).ok();
                    }
                    Err(error) => log::warn!("together: unreadable frame: {error}"),
                },
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    }
    wire.send(Wire::Closed(fatal)).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playing_state_moves_on_with_the_hub_clock() {
        let track = serde_json::from_str(
            r#"{"source":"yt","id":"dQw4w9WgXcQ","title":"t","artist":"a","duration":200}"#,
        )
        .unwrap();
        let mut shared = Shared {
            track,
            position: 10_000,
            playing: true,
            at: 1_000,
            by: String::new(),
        };
        assert_eq!(due(&shared, 4_000), 13_000);
        shared.playing = false;
        assert_eq!(due(&shared, 4_000), 10_000);
    }

    #[test]
    fn hub_addresses_become_socket_urls() {
        assert_eq!(
            socket_url("http://127.0.0.1:8797/", "/api/together"),
            "ws://127.0.0.1:8797/api/together"
        );
        assert_eq!(
            socket_url("100.1.2.3:8797", "/api/together"),
            "ws://100.1.2.3:8797/api/together"
        );
    }

    /// The welcome carries the room's state and queue as whole frames, as the hub sends them.
    #[test]
    fn a_welcome_with_state_and_queue_parses() {
        let text = r#"{"type":"welcome","room":"ABCDEF","member":"0123456789abcdef","now":5,
            "members":["Shizu"],"chat":[],
            "state":{"type":"state","track":{"source":"yt","id":"dQw4w9WgXcQ","title":"t",
              "artist":"a","duration":1},"position":0,"playing":true,"at":5,"by":"Shizu"},
            "queue":{"type":"queue","tracks":[],"index":0,"by":"Shizu"}}"#;
        let Incoming::Welcome { state, queue, .. } = serde_json::from_str(text).unwrap() else {
            panic!("not a welcome");
        };
        assert!(matches!(state.as_deref(), Some(Incoming::State(_))));
        assert!(matches!(queue.as_deref(), Some(Incoming::Queue { .. })));
        assert!(matches!(
            serde_json::from_str(r#"{"type":"chat","name":"a","text":"b","at":1}"#).unwrap(),
            Incoming::Other
        ));
    }
}
