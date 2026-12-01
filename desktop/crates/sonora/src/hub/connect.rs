//! Hikari Connect (docs/SYNC.md): every device signed in to the same hub profile sees the
//! others, one of them plays, and any of them can steer it or move playback to another one.
//! Memory only, like Listen Together rooms.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    extract::ws::{Message, WebSocketUpgrade},
    response::Response,
};
use futures::{Sink, Stream, StreamExt as _};
use serde::{Deserialize, Serialize};
use tokio::{sync::mpsc, time};

use super::protocol::valid_id;
use super::together::{
    IDLE_TIMEOUT, JOIN_TIMEOUT, MAX_MESSAGE_BYTES, MAX_TRACKS, PING_INTERVAL, Track, display_name,
    send, unix_ms, within,
};

const MAX_PROFILES: usize = 200;
const MAX_DEVICES: usize = 20;
const OUTBOX: usize = 32;
const MAX_POSITION: u32 = 86_400_000;

type ConnectError = &'static str;

/// Share one handle across every listener serving the same hub.
#[derive(Clone, Default)]
pub struct Profiles(Arc<Mutex<HashMap<String, Group>>>);

/// The devices online for one profile, which of them plays, and what it last played.
#[derive(Default)]
struct Group {
    devices: Vec<Device>,
    active: Option<String>,
    /// The active device's last state, kept (paused) after it leaves so a transfer can pick
    /// its song up on another device.
    state: Option<HubState>,
    queue: Option<Arc<ServerFrame>>,
    pending_move: Option<PendingMove>,
    separate: bool,
}

struct PendingMove {
    source: String,
    target: String,
    track: Track,
    expires: u64,
}

struct Device {
    info: DeviceInfo,
    seen: u64,
    /// Which socket owns this entry: a reconnect with the same id replaces it.
    token: u64,
    /// Its own last queue, which becomes the profile's queue when it turns active.
    queue: Option<Arc<ServerFrame>>,
    separate: bool,
    local_state: Option<HubState>,
    /// Dropping the entry drops this sender, which ends that device's socket.
    outbox: mpsc::Sender<Arc<ServerFrame>>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DeviceInfo {
    id: String,
    name: String,
    kind: Kind,
    version: String,
    #[serde(rename = "canPlay")]
    can_play: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Pc,
    Phone,
    Quest,
    Tv,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Play,
    Pause,
    Seek,
    Next,
    Previous,
    Volume,
    Index,
    Track,
    Add,
    PlayNext,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum ClientFrame {
    Hello {
        profile: String,
        device: DeviceInfo,
    },
    State {
        track: Track,
        position: u32,
        playing: bool,
        volume: u8,
        shuffle: bool,
        repeat: Repeat,
    },
    Queue {
        tracks: Vec<Track>,
        index: u64,
    },
    // deny_unknown_fields rules out flatten here, so the command fields are spelled out
    Command {
        to: String,
        action: Action,
        #[serde(default)]
        position: Option<u32>,
        #[serde(default)]
        volume: Option<u8>,
        #[serde(default)]
        index: Option<u64>,
        #[serde(default)]
        track: Option<Track>,
        #[serde(default)]
        tracks: Option<Vec<Track>>,
    },
    Transfer {
        to: String,
        #[serde(default)]
        local: bool,
    },
    Mode {
        separate: bool,
        #[serde(default)]
        group: bool,
    },
    Leave {},
}

#[derive(Clone, Serialize)]
struct Command {
    action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volume: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    track: Option<Track>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tracks: Option<Vec<Track>>,
}

#[derive(Clone, Serialize)]
struct HubState {
    track: Track,
    position: u32,
    playing: bool,
    volume: u8,
    shuffle: bool,
    repeat: Repeat,
    at: u64,
    from: String,
}

impl HubState {
    /// Where the track is at hub time `now`, stamped `now`.
    fn at(&self, now: u64) -> Self {
        let mut state = self.clone();
        if state.playing {
            let gone = now.saturating_sub(state.at).min(u64::from(MAX_POSITION));
            state.position = (u64::from(state.position) + gone).min(u64::from(MAX_POSITION)) as u32;
        }
        state.at = now;
        state
    }
}

#[derive(Serialize)]
struct Listed<'a> {
    #[serde(flatten)]
    info: &'a DeviceInfo,
    seen: u64,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ServerFrame {
    Welcome {
        device: String,
        now: u64,
        devices: serde_json::Value,
        active: Option<String>,
        state: Option<Box<Self>>,
        queue: Option<Arc<Self>>,
    },
    Devices {
        devices: serde_json::Value,
        active: Option<String>,
    },
    State(HubState),
    Queue {
        tracks: Vec<Track>,
        index: u64,
        from: String,
    },
    Command {
        from: String,
        #[serde(flatten)]
        command: Command,
    },
    Play {
        from: String,
        state: Box<Self>,
        queue: Option<Arc<Self>>,
    },
    Joined {},
    Mode { separate: bool },
    Error {
        error: ConnectError,
    },
}

impl Group {
    fn separate_group(&mut self) {
        if self.separate {
            return;
        }
        self.separate = true;
        self.pending_move = None;
        for device in &mut self.devices {
            device.separate = true;
            if self.active.as_ref() == Some(&device.info.id) {
                device.local_state = self.state.clone();
            }
        }
        self.active = None;
        self.fan_out(Arc::new(ServerFrame::Mode { separate: true }), None);
        self.announce();
    }

    fn reconnect_candidate(&self, requester: &str) -> Option<&Device> {
        self.devices.iter()
            .filter(|device| device.local_state.is_some())
            .max_by_key(|device| (device.info.id != requester, device.local_state.as_ref().map(|state| state.at)))
    }

    fn rejoin_group(&mut self, winner: Option<&str>) {
        self.separate = false;
        self.pending_move = None;
        for device in &mut self.devices {
            device.separate = false;
            device.local_state = None;
            if Some(device.info.id.as_str()) != winner {
                device.queue = None;
                let _ = device.outbox.try_send(Arc::new(ServerFrame::Joined {}));
            }
        }
        self.fan_out(Arc::new(ServerFrame::Mode { separate: false }), None);
    }

    fn listed(&self) -> serde_json::Value {
        let listed: Vec<_> = self
            .devices
            .iter()
            .map(|device| Listed {
                info: &device.info,
                seen: device.seen,
            })
            .collect();
        serde_json::to_value(listed).unwrap_or_default()
    }

    fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|device| device.info.id == id)
    }

    fn deliver(&self, to: &str, frame: Arc<ServerFrame>) {
        if let Some(device) = self.device(to) {
            // shortcut: a full outbox drops the frame; a stuck socket closes within the write
            // timeout anyway. Upgrade to dropping the device if lost frames ever show up.
            if device.outbox.try_send(frame).is_err() {
                log::warn!("connect: {} is not keeping up", device.info.id);
            }
        }
    }

    fn fan_out(&self, frame: Arc<ServerFrame>, except: Option<&str>) {
        for device in &self.devices {
            if Some(device.info.id.as_str()) != except {
                self.deliver(&device.info.id, frame.clone());
            }
        }
    }

    fn announce(&self) {
        self.fan_out(
            Arc::new(ServerFrame::Devices {
                devices: self.listed(),
                active: self.active.clone(),
            }),
            None,
        );
    }
}

/// Owns one device's presence until its socket exits, including task cancellation.
struct Session {
    profiles: Profiles,
    profile: String,
    device: String,
    token: u64,
    outbox: mpsc::Receiver<Arc<ServerFrame>>,
}

impl Profiles {
    fn hello(
        &self,
        profile: String,
        mut info: DeviceInfo,
        now: u64,
    ) -> Result<(Session, ServerFrame), ConnectError> {
        let mut profiles = self.0.lock().unwrap();
        if !profiles.contains_key(&profile) && profiles.len() >= MAX_PROFILES {
            return Err("Too many profiles are connected");
        }
        let group = profiles.entry(profile.clone()).or_default();
        // The newest socket wins: a phone that switched networks must not wait for its old,
        // half-open socket to time out. Dropping the old entry closes that socket.
        let replaced = group.devices.iter().position(|d| d.info.id == info.id);
        let old = replaced.map(|index| group.devices.remove(index));
        if group.devices.len() >= MAX_DEVICES {
            if group.devices.is_empty() {
                profiles.remove(&profile);
            }
            return Err("Too many devices on this profile");
        }
        info.name = display_name(&info.name);
        let token = random_token();
        let (outbox, inbox) = mpsc::channel(OUTBOX);
        let device = info.id.clone();
        group.devices.push(Device {
            info,
            seen: now,
            token,
            queue: old.as_ref().and_then(|device| device.queue.clone()),
            separate: group.separate,
            local_state: old.and_then(|device| device.local_state),
            outbox,
        });
        group.fan_out(
            Arc::new(ServerFrame::Devices {
                devices: group.listed(),
                active: group.active.clone(),
            }),
            Some(&device),
        );
        if group.separate {
            group.deliver(&device, Arc::new(ServerFrame::Mode { separate: true }));
        }
        let welcome = ServerFrame::Welcome {
            device: device.clone(),
            now,
            devices: group.listed(),
            active: group.active.clone(),
            state: group.state.clone().map(|s| Box::new(ServerFrame::State(s))),
            queue: group.queue.clone(),
        };
        let session = Session {
            profiles: self.clone(),
            profile,
            device,
            token,
            outbox: inbox,
        };
        Ok((session, welcome))
    }
}

impl Session {
    /// Returns false after an explicit leave.
    fn apply(&mut self, frame: ClientFrame, now: u64) -> Result<bool, ConnectError> {
        let mut profiles = self.profiles.0.lock().unwrap();
        let Some(group) = profiles.get_mut(&self.profile) else {
            return Ok(false);
        };
        let Some(me) = group
            .devices
            .iter()
            .position(|d| d.info.id == self.device && d.token == self.token)
        else {
            return Ok(false); // replaced by a newer socket
        };
        group.devices[me].seen = now;
        let id = self.device.clone();
        match frame {
            ClientFrame::Hello { .. } => return Err("Already said hello"),
            ClientFrame::Leave {} => return Ok(false),
            ClientFrame::State {
                track,
                position,
                playing,
                volume,
                shuffle,
                repeat,
            } => {
                let was = group.active.clone();
                let mine = was.as_deref() == Some(id.as_str());
                let state = HubState {
                    track,
                    position,
                    playing,
                    volume,
                    shuffle,
                    repeat,
                    at: now,
                    from: id.clone(),
                };
                let completing_move = playing && group.pending_move.as_ref().is_some_and(|pending| {
                    pending.target == id && now <= pending.expires && pending.track.same_recording(&state.track)
                });
                if group.devices[me].separate && !completing_move {
                    group.devices[me].local_state = Some(state);
                    return Ok(true);
                }
                // A late pause from the previous active device must leave the new state alone.
                if !mine && !playing {
                    return Ok(true);
                }
                if completing_move {
                    let pending = group.pending_move.take().expect("matched pending move");
                    if group.separate {
                        group.rejoin_group(Some(&id));
                    } else {
                        if let Some(source) = group.devices.iter_mut().find(|d| d.info.id == pending.source) {
                            source.separate = false;
                            source.local_state = None;
                            source.queue = None;
                        }
                        group.deliver(&pending.source, Arc::new(ServerFrame::Joined {}));
                    }
                }
                group.state = Some(state.clone());
                group.fan_out(Arc::new(ServerFrame::State(state)), Some(&id));
                if !mine {
                    group.active = Some(id.clone());
                    group.queue = group.device(&id).and_then(|d| d.queue.clone());
                    if let Some(queue) = &group.queue {
                        group.fan_out(queue.clone(), Some(&id));
                    }
                    if let Some(old) = was {
                        group.deliver(
                            &old,
                            Arc::new(ServerFrame::Command {
                                from: id.clone(),
                                command: Command::action(Action::Pause),
                            }),
                        );
                    }
                    group.announce();
                }
            }
            ClientFrame::Queue { tracks, index } => {
                let queue = Arc::new(ServerFrame::Queue {
                    tracks,
                    index,
                    from: id.clone(),
                });
                group.devices[me].queue = Some(queue.clone());
                if group.active.as_deref() == Some(id.as_str()) {
                    group.queue = Some(queue.clone());
                    group.fan_out(queue, Some(&id));
                }
            }
            ClientFrame::Command {
                to,
                action,
                position,
                volume,
                index,
                track,
                tracks,
            } => {
                let command = Command {
                    action,
                    position,
                    volume,
                    index,
                    track,
                    tracks,
                };
                let target = group.device(&to).ok_or("That device is not connected")?;
                if group.devices[me].separate || target.separate {
                    return Err("That device is listening separately");
                }
                group.deliver(&to, Arc::new(ServerFrame::Command { from: id, command }));
            }
            ClientFrame::Transfer { to, local } => {
                if !local && group.active.as_deref() == Some(to.as_str()) {
                    return Ok(true);
                }
                let target = group
                    .devices
                    .iter_mut()
                    .find(|device| device.info.id == to)
                    .ok_or("That device is not connected")?;
                if !target.info.can_play {
                    return Err("That device cannot play");
                }
                if group.separate {
                    let source = &group.devices[me];
                    let source = if source.local_state.is_some() {
                        Some(source)
                    } else {
                        group.reconnect_candidate(&id)
                    };
                    let source = source.ok_or("Nothing is queued on the connected devices")?;
                    let mut state = source.local_state.as_ref().expect("selected device has state").at(now);
                    let queue = source.queue.clone();
                    let source_id = source.info.id.clone();
                    if source_id == to {
                        group.state = Some(state.clone());
                        group.queue = queue;
                        group.active = Some(to.clone());
                        group.rejoin_group(Some(&to));
                        group.fan_out(Arc::new(ServerFrame::State(state)), Some(&to));
                        if let Some(queue) = &group.queue {
                            group.fan_out(queue.clone(), Some(&to));
                        }
                        group.announce();
                        return Ok(true);
                    }
                    if group.pending_move.as_ref().is_some_and(|pending| pending.expires >= now) {
                        return Err("A move is already in progress");
                    }
                    group.pending_move = Some(PendingMove {
                        source: source_id,
                        target: to.clone(),
                        track: state.track.clone(),
                        expires: now.saturating_add(60_000),
                    });
                    state.playing = true;
                    group.deliver(&to, Arc::new(ServerFrame::Play {
                        from: id,
                        state: Box::new(ServerFrame::State(state)),
                        queue,
                    }));
                    return Ok(true);
                }
                let (state, queue) = if local {
                    let source = &group.devices[me];
                    if !source.separate || id == to {
                        return Err("No separate playback to move");
                    }
                    (source.local_state.as_ref(), source.queue.clone())
                } else {
                    (group.state.as_ref(), group.queue.clone())
                };
                let mut state = state.ok_or("Nothing is playing")?.at(now);
                if local {
                    group.pending_move = Some(PendingMove {
                        source: id.clone(),
                        target: to.clone(),
                        track: state.track.clone(),
                        expires: now.saturating_add(60_000),
                    });
                }
                state.playing = true;
                let play = ServerFrame::Play {
                    from: id,
                    state: Box::new(ServerFrame::State(state)),
                    queue,
                };
                group.deliver(&to, Arc::new(play));
            }
            ClientFrame::Mode { separate, group: all } => {
                if all && separate {
                    group.separate_group();
                    return Ok(true);
                }
                if group.separate {
                    if !separate {
                        let winner = group.reconnect_candidate(&id);
                        let state = winner.and_then(|device| device.local_state.clone()).map(|state| state.at(now));
                        let queue = winner.and_then(|device| device.queue.clone());
                        let winner = winner.map(|device| device.info.id.clone());
                        group.state = state.clone();
                        group.queue = queue.clone();
                        group.active = winner.clone();
                        group.rejoin_group(winner.as_deref());
                        if let Some(state) = state {
                            group.fan_out(Arc::new(ServerFrame::State(state)), winner.as_deref());
                        }
                        if let Some(queue) = queue {
                            group.fan_out(queue, winner.as_deref());
                        }
                        group.announce();
                    }
                    return Ok(true);
                }
                if group.devices[me].separate == separate {
                    return Ok(true);
                }
                group.devices[me].separate = separate;
                group.devices[me].local_state = None;
                group.devices[me].queue = None;
                if group
                    .pending_move
                    .as_ref()
                    .is_some_and(|pending| pending.source == id)
                {
                    group.pending_move = None;
                }
                if separate && group.active.as_deref() == Some(id.as_str()) {
                    group.active = None;
                    if let Some(state) = &group.state {
                        let mut paused = state.at(now);
                        paused.playing = false;
                        group.state = Some(paused.clone());
                        group.fan_out(Arc::new(ServerFrame::State(paused)), Some(&id));
                    }
                    group.announce();
                }
            }
        }
        Ok(true)
    }
}

impl Command {
    fn action(action: Action) -> Self {
        Self {
            action,
            position: None,
            volume: None,
            index: None,
            track: None,
            tracks: None,
        }
    }

    fn valid(&self) -> bool {
        self.position.is_none_or(|p| p <= MAX_POSITION)
            && self.volume.is_none_or(|v| v <= 100)
            && self.track.as_ref().is_none_or(Track::valid)
            && self.tracks.as_ref().is_none_or(|tracks| {
                !tracks.is_empty() && tracks.len() <= MAX_TRACKS && tracks.iter().all(Track::valid)
            })
            && match self.action {
                Action::Seek => self.position.is_some(),
                Action::Volume => self.volume.is_some(),
                Action::Index => self.index.is_some(),
                Action::Track => self.track.is_some(),
                Action::Add | Action::PlayNext => self.tracks.is_some(),
                _ => true,
            }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut profiles = self.profiles.0.lock().unwrap();
        let Some(group) = profiles.get_mut(&self.profile) else {
            return;
        };
        let before = group.devices.len();
        group
            .devices
            .retain(|d| !(d.info.id == self.device && d.token == self.token));
        if group.devices.len() == before {
            return; // a newer socket for the same device owns the entry
        }
        if group.active.as_deref() == Some(self.device.as_str()) {
            group.active = None;
            let now = unix_ms();
            if let Some(state) = &mut group.state {
                *state = state.at(now);
                state.playing = false;
            }
        }
        if group.devices.is_empty() {
            profiles.remove(&self.profile);
        } else {
            group.announce();
        }
    }
}

fn random_token() -> u64 {
    let mut bytes = [0; 8];
    // a token only tells two sockets of one device apart, so a weak one is fine
    getrandom::fill(&mut bytes).ok();
    u64::from_ne_bytes(bytes)
}

/// Upgrade GET /api/connect after the listener has applied its peer policy.
pub fn upgrade(ws: WebSocketUpgrade, profiles: Profiles) -> Response {
    ws.read_buffer_size(8 * 1024)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .max_message_size(MAX_MESSAGE_BYTES)
        .max_write_buffer_size(MAX_MESSAGE_BYTES + 128 * 1024)
        .on_upgrade(move |socket| {
            let (outgoing, incoming) = socket.split();
            serve(incoming, outgoing, profiles)
        })
}

async fn serve<E>(
    mut incoming: impl Stream<Item = Result<Message, E>> + Unpin,
    mut outgoing: impl Sink<Message> + Unpin,
    profiles: Profiles,
) {
    let hello = time::timeout(JOIN_TIMEOUT, async {
        loop {
            match incoming.next().await? {
                Ok(Message::Text(text)) => {
                    return Some(match decode(text.as_str()) {
                        Ok(ClientFrame::Hello { profile, device }) => {
                            profiles.hello(profile, device, unix_ms())
                        }
                        Ok(_) => Err("Say hello first"),
                        Err(error) => Err(error),
                    });
                }
                Ok(Message::Binary(_)) => return Some(Err("Expected a JSON text message")),
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(Message::Ping(_) | Message::Pong(_)) => {}
            }
        }
    })
    .await;

    let (mut session, welcome) = match hello {
        Ok(Some(Ok(joined))) => joined,
        Ok(Some(Err(error))) => {
            let _ = send_frame(&mut outgoing, &ServerFrame::Error { error }).await;
            let _ = send(&mut outgoing, Message::Close(None)).await;
            return;
        }
        Ok(None) => return,
        Err(_) => {
            let _ = send(&mut outgoing, Message::Close(None)).await;
            return;
        }
    };
    if !send_frame(&mut outgoing, &welcome).await {
        return;
    }
    drop(welcome);

    let mut last_seen = time::Instant::now();
    let mut ping = time::interval_at(last_seen + PING_INTERVAL, PING_INTERVAL);
    ping.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    let close = loop {
        tokio::select! {
            _ = time::sleep_until(last_seen + IDLE_TIMEOUT) => break true,
            _ = ping.tick() => {
                if !send(&mut outgoing, Message::Ping(Default::default())).await {
                    break false;
                }
            }
            incoming = incoming.next() => {
                last_seen = time::Instant::now();
                let result = match incoming {
                    Some(Ok(Message::Text(text))) => decode(text.as_str())
                        .and_then(|frame| session.apply(frame, unix_ms())),
                    Some(Ok(Message::Binary(_))) => Err("Expected a JSON text message"),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break false,
                };
                match result {
                    Ok(true) => {}
                    Ok(false) => break true,
                    Err(error) => {
                        if !send_frame(&mut outgoing, &ServerFrame::Error { error }).await {
                            break false;
                        }
                    }
                }
            }
            frame = session.outbox.recv() => match frame {
                Some(frame) => {
                    if !send_frame(&mut outgoing, &frame).await {
                        break false;
                    }
                }
                None => break true, // a newer socket for this device took over
            }
        }
    };
    drop(session);
    if close {
        let _ = send(&mut outgoing, Message::Close(None)).await;
    }
}

async fn send_frame(outgoing: &mut (impl Sink<Message> + Unpin), frame: &ServerFrame) -> bool {
    match serde_json::to_string(frame) {
        Ok(text) => send(outgoing, Message::Text(text.into())).await,
        Err(_) => false,
    }
}

fn valid_device_id(id: &str) -> bool {
    (8..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn decode(text: &str) -> Result<ClientFrame, ConnectError> {
    let frame = serde_json::from_str(text).map_err(|_| "Invalid connect message")?;
    let valid = match &frame {
        ClientFrame::Hello { profile, device } => {
            valid_id(profile)
                && valid_device_id(&device.id)
                && within(&device.name, 30)
                && within(&device.version, 40)
        }
        ClientFrame::State {
            track,
            position,
            volume,
            ..
        } => *position <= MAX_POSITION && *volume <= 100 && track.valid(),
        ClientFrame::Queue { tracks, .. } => {
            tracks.len() <= MAX_TRACKS && tracks.iter().all(Track::valid)
        }
        ClientFrame::Command {
            to,
            action,
            position,
            volume,
            index,
            track,
            tracks,
        } => {
            valid_device_id(to)
                && Command {
                    action: *action,
                    position: *position,
                    volume: *volume,
                    index: *index,
                    track: track.clone(),
                    tracks: tracks.clone(),
                }
                .valid()
        }
        ClientFrame::Transfer { to, .. } => valid_device_id(to),
        ClientFrame::Mode { .. } | ClientFrame::Leave {} => true,
    };
    if !valid {
        return Err("Invalid connect message");
    }
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::SinkExt as _;
    use serde_json::{Value, json};

    macro_rules! fixture {
        ($path:literal) => {
            include_str!(concat!("../../../../../protocol/fixtures/", $path, ".json"))
        };
    }

    const PROFILE: &str = "8f14e45f-ceea-4e7a-9a1b-2c3d4e5f6a7b";
    const OTHER: &str = "00000000-0000-4000-8000-000000000000";
    const PC: &str = "pc0123456789abcd";
    const PHONE: &str = "ph0123456789abcd";

    fn info(id: &str, kind: Kind) -> DeviceInfo {
        DeviceInfo {
            id: id.into(),
            name: if id == PC { "Shizu's PC" } else { "POCO" }.into(),
            kind,
            version: "0.1.4".into(),
            can_play: true,
        }
    }

    fn hello(profiles: &Profiles, profile: &str, id: &str, now: u64) -> (Session, Value) {
        let kind = if id == PC { Kind::Pc } else { Kind::Phone };
        let (session, welcome) = profiles.hello(profile.into(), info(id, kind), now).unwrap();
        (session, wire(&welcome))
    }

    fn wire(frame: &ServerFrame) -> Value {
        serde_json::to_value(frame).unwrap()
    }

    fn parse(text: &str) -> ClientFrame {
        decode(text).unwrap()
    }

    fn recv(session: &mut Session) -> Option<Value> {
        session.outbox.try_recv().ok().map(|frame| wire(&frame))
    }

    fn drain(session: &mut Session) -> Vec<Value> {
        std::iter::from_fn(|| recv(session)).collect()
    }

    fn file(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn client_fixtures_parse_and_invalid_ones_are_refused() {
        for text in [
            fixture!("valid/connect.hello"),
            fixture!("valid/connect.state-client"),
            fixture!("valid/connect.queue-client"),
            fixture!("valid/connect.command-pause"),
            fixture!("valid/connect.command-seek"),
            fixture!("valid/connect.command-volume"),
            fixture!("valid/connect.command-index"),
            fixture!("valid/connect.command-track"),
            fixture!("valid/connect.transfer"),
            fixture!("valid/connect.transfer-local"),
            fixture!("valid/connect.mode"),
            fixture!("valid/connect.command-playnext"),
            fixture!("valid/connect.leave"),
        ] {
            parse(text);
        }
        for text in [
            fixture!("invalid/connect.command-no-to"),
            fixture!("invalid/connect.command-seek-no-position"),
            fixture!("invalid/connect.command-bad-action"),
            fixture!("invalid/connect.command-playnext-empty"),
            fixture!("invalid/connect.hello-bad-kind"),
            fixture!("invalid/connect.hello-bad-profile"),
            fixture!("invalid/connect.hello-device-with-seen"),
            fixture!("invalid/connect.state-client-with-at"),
            fixture!("invalid/connect.state-volume-over"),
        ] {
            assert!(decode(text).is_err(), "{text}");
        }
    }

    #[test]
    fn separate_playback_moves_to_an_active_device_and_reconnects_the_source() {
        let profiles = Profiles::default();
        let quest_id = "quest0123456789";
        let (mut pc, _) = hello(&profiles, PROFILE, PC, 1);
        let (mut phone, _) = hello(&profiles, PROFILE, PHONE, 2);
        let (mut quest, _) = hello(&profiles, PROFILE, quest_id, 3);
        pc.apply(parse(fixture!("valid/connect.queue-client")), 4)
            .unwrap();
        pc.apply(parse(fixture!("valid/connect.state-client")), 5)
            .unwrap();
        drain(&mut pc);
        drain(&mut phone);
        drain(&mut quest);

        quest
            .apply(parse(fixture!("valid/connect.command-playnext")), 6)
            .unwrap();
        let command = recv(&mut pc).unwrap();
        assert_eq!(command["action"], "playnext");
        assert_eq!(command["tracks"].as_array().unwrap().len(), 1);
        assert!(drain(&mut phone).is_empty());

        phone
            .apply(parse(fixture!("valid/connect.mode")), 7)
            .unwrap();
        let mut local = file(fixture!("valid/connect.state-client"));
        local["track"]["id"] = json!("abcdefghijk");
        let local_queue = json!({"type": "queue", "index": 0, "tracks": [local["track"].clone()]});
        phone.apply(parse(&local_queue.to_string()), 8).unwrap();
        phone.apply(parse(&local.to_string()), 9).unwrap();
        assert!(drain(&mut pc).is_empty());
        assert!(drain(&mut quest).is_empty());

        phone
            .apply(parse(fixture!("valid/connect.transfer-local")), 10)
            .unwrap();
        let handoff = recv(&mut pc).unwrap();
        assert_eq!(handoff["type"], "play");
        assert_eq!(handoff["queue"]["tracks"][0]["id"], "abcdefghijk");
        assert!(drain(&mut phone).is_empty());

        pc.apply(parse(&local_queue.to_string()), 11).unwrap();
        pc.apply(parse(&local.to_string()), 12).unwrap();
        let phone_frames = drain(&mut phone);
        assert!(phone_frames.contains(&file(fixture!("valid/connect.joined"))));
        assert_eq!(phone_frames.last().unwrap()["track"]["id"], "abcdefghijk");
        let quest_frames = drain(&mut quest);
        assert_eq!(quest_frames.last().unwrap()["track"]["id"], "abcdefghijk");

        phone
            .apply(parse(fixture!("valid/connect.command-playnext")), 13)
            .unwrap();
        assert_eq!(recv(&mut pc).unwrap()["from"], PHONE);
    }

    #[test]
    fn profile_mode_keeps_the_other_queue_or_falls_back_to_the_requester() {
        for other_has_queue in [false, true] {
            let profiles = Profiles::default();
            let (mut pc, _) = hello(&profiles, PROFILE, PC, 1);
            let (mut phone, _) = hello(&profiles, PROFILE, PHONE, 2);
            phone.apply(parse(r#"{"type":"mode","group":true,"separate":true}"#), 3).unwrap();
            for frames in [drain(&mut pc), drain(&mut phone)] {
                assert!(frames.contains(&json!({"type":"mode","separate":true})));
            }
            phone.apply(parse(fixture!("valid/connect.state-client")), 4).unwrap();
            if other_has_queue {
                pc.apply(parse(fixture!("valid/connect.state-client")), 5).unwrap();
            }
            phone.apply(parse(r#"{"type":"mode","group":true,"separate":false}"#), 6).unwrap();
            let (winner, loser, winner_id) = if other_has_queue {
                (&mut pc, &mut phone, PC)
            } else {
                (&mut phone, &mut pc, PHONE)
            };
            let won = drain(winner);
            let lost = drain(loser);
            assert!(!won.contains(&json!({"type":"joined"})));
            assert!(lost.contains(&json!({"type":"joined"})));
            for frames in [won, lost] {
                assert!(frames.contains(&json!({"type":"mode","separate":false})));
                assert!(frames.iter().any(|frame| frame["type"] == "devices" && frame["active"] == winner_id));
            }
        }
    }

    #[test]
    fn profile_move_uses_the_requesters_queue_and_waits_for_the_target() {
        let profiles = Profiles::default();
        let (mut pc, _) = hello(&profiles, PROFILE, PC, 1);
        let (mut phone, _) = hello(&profiles, PROFILE, PHONE, 2);
        pc.apply(parse(r#"{"type":"mode","group":true,"separate":true}"#), 3).unwrap();
        drain(&mut pc);
        drain(&mut phone);
        let mut source = file(fixture!("valid/connect.state-client"));
        source["track"]["id"] = json!("abcdefghijk");
        let queue = json!({"type":"queue","index":0,"tracks":[source["track"].clone()]});
        pc.apply(parse(&queue.to_string()), 4).unwrap();
        pc.apply(parse(&source.to_string()), 5).unwrap();
        phone.apply(parse(fixture!("valid/connect.state-client")), 6).unwrap();
        pc.apply(parse(&json!({"type":"transfer","to":PHONE,"local":true}).to_string()), 7).unwrap();
        let play = recv(&mut phone).unwrap();
        assert_eq!(play["state"]["track"]["id"], "abcdefghijk");
        assert_eq!(play["queue"]["tracks"][0]["id"], "abcdefghijk");
        assert!(drain(&mut pc).is_empty());
        phone.apply(parse(&queue.to_string()), 8).unwrap();
        phone.apply(parse(&source.to_string()), 9).unwrap();
        assert!(drain(&mut pc).contains(&json!({"type":"joined"})));
        assert!(drain(&mut phone).contains(&json!({"type":"mode","separate":false})));
    }

    /// The phone plays, the PC joins and hears it, then pulls playback over: the hub frames
    /// match the fixtures byte for byte as parsed JSON.
    #[test]
    fn hub_frames_match_the_fixtures_through_a_transfer() {
        let profiles = Profiles::default();
        let (mut phone, _) = hello(&profiles, PROFILE, PHONE, 1764370000000);
        phone
            .apply(parse(fixture!("valid/connect.queue-client")), 1764370000000)
            .unwrap();
        phone
            .apply(parse(fixture!("valid/connect.state-client")), 1764370000000)
            .unwrap();
        drain(&mut phone);

        let (mut pc, welcome) = hello(&profiles, PROFILE, PC, 1764370000500);
        assert_eq!(welcome, file(fixture!("valid/connect.welcome")));
        assert_eq!(recv(&mut phone).unwrap()["type"], "devices");

        pc.apply(parse(fixture!("valid/connect.command-seek")), 0)
            .unwrap();
        assert_eq!(
            recv(&mut phone).unwrap(),
            file(fixture!("valid/connect.command-hub"))
        );
        assert_eq!(recv(&mut pc), None, "a command goes to its target only");

        pc.apply(parse(fixture!("valid/connect.transfer")), 1764370002500)
            .unwrap();
        assert_eq!(recv(&mut pc).unwrap(), file(fixture!("valid/connect.play")));
        assert_eq!(
            recv(&mut phone),
            None,
            "the source keeps playing until the target does"
        );

        // The PC starts and reports it: it turns active and the hub pauses the phone.
        let mut state = file(fixture!("valid/connect.state-client"));
        state["position"] = json!(63750);
        pc.apply(parse(&state.to_string()), 1764370003000).unwrap();
        let heard = drain(&mut phone);
        assert_eq!(heard[0]["type"], "state");
        assert_eq!(heard[0]["from"], PC);
        assert_eq!(
            heard[1],
            json!({"type": "command", "from": PC, "action": "pause"})
        );
        assert_eq!(heard[2]["type"], "devices");
        assert_eq!(heard[2]["active"], PC);
        assert_eq!(drain(&mut pc).last().unwrap()["active"], PC);

        // The phone's own pause after losing active is stale and changes nothing.
        let mut paused = file(fixture!("valid/connect.state-client"));
        paused["playing"] = json!(false);
        phone
            .apply(parse(&paused.to_string()), 1764370003100)
            .unwrap();
        assert_eq!(recv(&mut pc), None);
        let group = &profiles.0.lock().unwrap()[PROFILE];
        assert_eq!(group.active.as_deref(), Some(PC));
        assert!(group.state.as_ref().unwrap().playing);
    }

    #[test]
    fn presence_joins_leaves_and_hands_the_last_state_on() {
        let profiles = Profiles::default();
        let (mut pc, welcome) = hello(&profiles, PROFILE, PC, 1764370000500);
        let alone = file(fixture!("valid/connect.welcome-alone"));
        assert_eq!(welcome, alone);

        let (mut phone, welcome) = hello(&profiles, PROFILE, PHONE, 1764370001000);
        assert_eq!(welcome["devices"].as_array().unwrap().len(), 2);
        let devices = recv(&mut pc).unwrap();
        assert_eq!(devices["type"], "devices");
        assert_eq!(devices["devices"][1]["id"], PHONE);

        phone
            .apply(parse(fixture!("valid/connect.state-client")), 1764370001000)
            .unwrap();
        assert_eq!(recv(&mut pc).unwrap()["type"], "state");
        drain(&mut pc);
        drop(phone);
        let left = recv(&mut pc).unwrap();
        assert_eq!(left["devices"].as_array().unwrap().len(), 1);
        assert_eq!(left["active"], Value::Null);
        {
            let group = &profiles.0.lock().unwrap()[PROFILE];
            let state = group.state.as_ref().unwrap();
            assert!(!state.playing, "a vanished player is paused where it was");
            assert!(state.position >= 61250);
        }

        // The PC can still take the phone's song.
        pc.apply(parse(r#"{"type":"transfer","to":"pc0123456789abcd"}"#), 0)
            .unwrap();
        let play = recv(&mut pc).unwrap();
        assert_eq!(play["type"], "play");
        assert_eq!(play["state"]["playing"], true);

        drop(pc);
        assert!(
            profiles.0.lock().unwrap().is_empty(),
            "an empty profile is forgotten"
        );
    }

    #[test]
    fn a_reconnect_with_the_same_id_replaces_the_old_socket() {
        let profiles = Profiles::default();
        let (mut pc, _) = hello(&profiles, PROFILE, PC, 1);
        let (old, _) = hello(&profiles, PROFILE, PHONE, 2);
        drain(&mut pc);
        let (mut new, _) = hello(&profiles, PROFILE, PHONE, 3);
        let mut old = old;
        assert!(
            matches!(
                old.outbox.try_recv(),
                Err(mpsc::error::TryRecvError::Disconnected)
            ),
            "the old socket's outbox is closed"
        );
        assert_eq!(
            old.apply(ClientFrame::Leave {}, 4),
            Ok(false),
            "a replaced socket ends"
        );
        drop(old);
        assert_eq!(profiles.0.lock().unwrap()[PROFILE].devices.len(), 2);
        // the replacement was announced once, the old socket's exit announced nothing
        assert_eq!(drain(&mut pc).len(), 1);
        new.apply(parse(fixture!("valid/connect.state-client")), 5)
            .unwrap();
        assert_eq!(drain(&mut pc).first().unwrap()["from"], PHONE);
    }

    #[test]
    fn profiles_never_see_each_other() {
        let profiles = Profiles::default();
        let (mut a, _) = hello(&profiles, PROFILE, PC, 1);
        let (mut b, welcome) = hello(&profiles, OTHER, PHONE, 2);
        assert_eq!(welcome["devices"].as_array().unwrap().len(), 1);
        assert_eq!(recv(&mut a), None);

        b.apply(parse(fixture!("valid/connect.state-client")), 3)
            .unwrap();
        b.apply(parse(fixture!("valid/connect.queue-client")), 3)
            .unwrap();
        assert_eq!(recv(&mut a), None);
        assert_eq!(
            a.apply(parse(fixture!("valid/connect.command-pause")), 4),
            Err("That device is not connected")
        );
        assert_eq!(
            a.apply(parse(fixture!("valid/connect.transfer")), 4),
            Err("Nothing is playing")
        );
        assert_eq!(drain(&mut b).len(), 1, "only b's own devices frame");
    }

    #[test]
    fn only_the_active_device_shares_its_queue_and_caps_hold() {
        let profiles = Profiles::default();
        let (mut pc, _) = hello(&profiles, PROFILE, PC, 1);
        let (mut phone, _) = hello(&profiles, PROFILE, PHONE, 2);
        drain(&mut pc);
        phone
            .apply(parse(fixture!("valid/connect.queue-client")), 3)
            .unwrap();
        assert_eq!(
            recv(&mut pc),
            None,
            "a queue from a device that does not play stays put"
        );
        phone
            .apply(parse(fixture!("valid/connect.state-client")), 4)
            .unwrap();
        let heard = drain(&mut pc);
        assert_eq!(
            heard
                .iter()
                .map(|f| f["type"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["state", "queue", "devices"]
        );

        let extra: Vec<_> = (2..MAX_DEVICES)
            .map(|n| hello(&profiles, PROFILE, &format!("device{n:04}"), 5).0)
            .collect();
        assert!(
            profiles
                .hello(PROFILE.into(), info("onetoomany", Kind::Tv), 6)
                .is_err()
        );
        drop(extra);
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_device_expires_after_the_idle_timeout() {
        use futures::channel::mpsc as fmpsc;
        use std::convert::Infallible;

        let profiles = Profiles::default();
        let (mut pc, _) = hello(&profiles, PROFILE, PC, 1);
        let (mut incoming, frames) = fmpsc::channel::<Result<Message, Infallible>>(4);
        let (replies, mut outgoing) = fmpsc::channel(16);
        let socket = tokio::spawn(serve(frames, replies, profiles.clone()));
        incoming
            .send(Ok(Message::Text(fixture!("valid/connect.hello").into())))
            .await
            .unwrap();
        let Some(Message::Text(welcome)) = outgoing.next().await else {
            panic!("expected welcome")
        };
        assert_eq!(file(welcome.as_str())["type"], "welcome");
        assert_eq!(
            recv(&mut pc).unwrap()["devices"].as_array().unwrap().len(),
            2
        );

        // Nothing more arrives from the phone, not even a pong.
        let started = time::Instant::now();
        socket.await.unwrap();
        assert!(started.elapsed() >= IDLE_TIMEOUT);
        assert_eq!(profiles.0.lock().unwrap()[PROFILE].devices.len(), 1);
        assert_eq!(
            recv(&mut pc).unwrap()["devices"].as_array().unwrap().len(),
            1
        );
        drop(incoming);
    }
}
