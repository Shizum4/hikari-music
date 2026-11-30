//! In-memory Listen Together rooms and the WebSocket handler for an admitted hub peer.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::ws::{Message, WebSocketUpgrade},
    response::Response,
};
use futures::{Sink, SinkExt as _, Stream, StreamExt as _};
use serde::{Deserialize, Deserializer, Serialize};
use tokio::{sync::broadcast, time};

const CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const MAX_ROOMS: usize = 200;
const MAX_MEMBERS: usize = 20;
const MAX_RESUME_IDS: usize = MAX_MEMBERS;
const MAX_CHAT: usize = 50;
pub(super) const MAX_TRACKS: usize = 500;
// Allow even schema-sized queues encoded with JSON surrogate pairs.
pub(super) const MAX_MESSAGE_BYTES: usize = 24 * 1024 * 1024;
const ROOM_TTL: Duration = Duration::from_secs(30 * 60);
pub(super) const JOIN_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const PING_INTERVAL: Duration = Duration::from_secs(30);
pub(super) const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
const EVENT_BUFFER: usize = 8;

type RoomError = &'static str;

/// Share one handle across every listener serving the same hub.
#[derive(Clone, Default)]
pub struct Rooms(Arc<Mutex<HashMap<String, Room>>>);

struct Room {
    members: Vec<(String, String)>,
    detached: VecDeque<String>,
    empty_since: Option<Instant>,
    state: Option<Arc<ServerFrame>>,
    queue: Option<Arc<ServerFrame>>,
    chat: VecDeque<ChatLine>,
    events: broadcast::Sender<Arc<ServerFrame>>,
}

/// Owns the membership until the socket exits, including task cancellation.
struct Session {
    rooms: Rooms,
    room: String,
    member: String,
    name: String,
    can_resume: bool,
    events: broadcast::Receiver<Arc<ServerFrame>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum ClientFrame {
    Join {
        room: String,
        name: String,
        #[serde(default, deserialize_with = "present_string")]
        member: Option<String>,
    },
    Leave {},
    State {
        track: Track,
        position: u32,
        playing: bool,
    },
    Queue {
        tracks: Vec<Track>,
        index: u64,
    },
    Chat {
        text: String,
    },
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ServerFrame {
    Welcome {
        room: String,
        member: String,
        now: u64,
        members: Vec<String>,
        state: Option<Arc<Self>>,
        queue: Option<Arc<Self>>,
        chat: VecDeque<ChatLine>,
    },
    State {
        track: Track,
        position: u32,
        playing: bool,
        at: u64,
        by: String,
    },
    Queue {
        tracks: Vec<Track>,
        index: u64,
        by: String,
    },
    Members {
        members: Vec<String>,
    },
    Chat(ChatLine),
    Error {
        error: RoomError,
    },
}

#[derive(Clone, Serialize)]
struct ChatLine {
    name: String,
    text: String,
    at: u64,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Track {
    source: Source,
    id: String,
    title: String,
    artist: String,
    duration: u64,
    #[serde(
        default,
        deserialize_with = "present_string",
        skip_serializing_if = "Option::is_none"
    )]
    album: Option<String>,
    #[serde(
        default,
        deserialize_with = "present_string",
        skip_serializing_if = "Option::is_none"
    )]
    cover: Option<String>,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Source {
    Yt,
    Sc,
}

impl Track {
    pub(super) fn same_recording(&self, other: &Self) -> bool {
        self.source == other.source && self.id == other.id
    }

    pub(super) fn valid(&self) -> bool {
        let valid_id = match self.source {
            Source::Yt => {
                self.id.len() == 11
                    && self
                        .id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            }
            Source::Sc => {
                (1..=20).contains(&self.id.len())
                    && self.id.bytes().all(|byte| byte.is_ascii_digit())
            }
        };
        valid_id
            && within(&self.title, 500)
            && within(&self.artist, 500)
            && self.album.as_deref().is_none_or(|album| within(album, 500))
            && self
                .cover
                .as_deref()
                .is_none_or(|cover| within(cover, 2000))
    }
}

impl Room {
    fn new() -> Self {
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        Self {
            members: Vec::new(),
            detached: VecDeque::new(),
            empty_since: None,
            state: None,
            queue: None,
            chat: VecDeque::new(),
            events,
        }
    }

    fn names(&self) -> Vec<String> {
        self.members.iter().map(|(_, name)| name.clone()).collect()
    }

    fn broadcast_members(&self) {
        let _ = self.events.send(Arc::new(ServerFrame::Members {
            members: self.names(),
        }));
    }

    fn has_member(&self, member: &str) -> bool {
        self.members.iter().any(|(id, _)| id == member)
    }
}

impl Rooms {
    fn join(
        &self,
        mut code: String,
        name: String,
        resume: Option<String>,
        now: u64,
    ) -> Result<(Session, ServerFrame), RoomError> {
        let mut rooms = self.0.lock().unwrap();
        // Use monotonic time so wall-clock corrections cannot extend or shorten retention.
        rooms.retain(|_, room| {
            room.empty_since
                .is_none_or(|since| since.elapsed() < ROOM_TTL)
        });
        let creating = code.is_empty();
        if creating {
            if rooms.len() >= MAX_ROOMS {
                return Err("Too many rooms");
            }
            code = fresh_id(random_room_code, |code| rooms.contains_key(code))?;
        }

        let mut new_room = creating.then(Room::new);
        let room = match &mut new_room {
            Some(room) => room,
            None => rooms.get_mut(&code).ok_or("That room is closed")?,
        };
        if room.members.len() >= MAX_MEMBERS {
            return Err("That room is full");
        }
        if resume.as_deref().is_some_and(|id| room.has_member(id)) {
            return Err("That member is already connected");
        }
        let member = match resume.and_then(|id| room.detached.iter().position(|saved| saved == &id))
        {
            Some(index) => room.detached.remove(index).unwrap(),
            None => fresh_id(random_member_id, |id| {
                room.has_member(id) || room.detached.iter().any(|saved| saved == id)
            })?,
        };

        let name = display_name(&name);
        room.members.push((member.clone(), name.clone()));
        room.empty_since = None;

        // Snapshot and subscription share the mutation lock. Existing members see the
        // join immediately, and the joiner gets welcome before any later deltas.
        room.broadcast_members();
        let session = Session {
            rooms: self.clone(),
            room: code.clone(),
            member: member.clone(),
            name,
            can_resume: true,
            events: room.events.subscribe(),
        };
        let welcome = ServerFrame::Welcome {
            room: code.clone(),
            member,
            now,
            members: room.names(),
            state: room.state.clone(),
            queue: room.queue.clone(),
            chat: room.chat.clone(),
        };
        if let Some(room) = new_room {
            rooms.insert(code, room);
        }
        Ok((session, welcome))
    }
}

impl Session {
    /// Returns false after an explicit leave, which also retires the resume ID.
    fn apply(&mut self, frame: ClientFrame, now: u64) -> Result<bool, RoomError> {
        let mut rooms = self.rooms.0.lock().unwrap();
        let room = rooms.get_mut(&self.room).expect("active room");
        let event = match frame {
            ClientFrame::Join { .. } => return Err("Already joined a room"),
            ClientFrame::Leave {} => {
                self.can_resume = false;
                return Ok(false);
            }
            ClientFrame::State {
                track,
                position,
                playing,
            } => {
                let state = Arc::new(ServerFrame::State {
                    track,
                    position,
                    playing,
                    at: now,
                    by: self.name.clone(),
                });
                room.state = Some(state.clone());
                state
            }
            ClientFrame::Queue { tracks, index } => {
                let queue = Arc::new(ServerFrame::Queue {
                    tracks,
                    index,
                    by: self.name.clone(),
                });
                room.queue = Some(queue.clone());
                queue
            }
            ClientFrame::Chat { text } => {
                let line = ChatLine {
                    name: self.name.clone(),
                    text,
                    at: now,
                };
                if room.chat.len() == MAX_CHAT {
                    room.chat.pop_front();
                }
                room.chat.push_back(line.clone());
                Arc::new(ServerFrame::Chat(line))
            }
        };
        let _ = room.events.send(event);
        Ok(true)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut rooms = self.rooms.0.lock().unwrap();
        let room = rooms.get_mut(&self.room).expect("active room");
        room.members.retain(|(id, _)| id != &self.member);
        if self.can_resume {
            if room.detached.len() == MAX_RESUME_IDS {
                room.detached.pop_front();
            }
            room.detached.push_back(std::mem::take(&mut self.member));
        }
        if room.members.is_empty() {
            room.empty_since = Some(Instant::now());
        }
        room.broadcast_members();
    }
}

/// Upgrade GET /api/together after the listener has applied its peer policy.
pub fn upgrade(ws: WebSocketUpgrade, rooms: Rooms) -> Response {
    ws.read_buffer_size(8 * 1024)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .max_message_size(MAX_MESSAGE_BYTES)
        .max_write_buffer_size(MAX_MESSAGE_BYTES + 128 * 1024)
        .on_upgrade(move |socket| {
            let (outgoing, incoming) = socket.split();
            serve(incoming, outgoing, rooms)
        })
}

async fn serve<E>(
    mut incoming: impl Stream<Item = Result<Message, E>> + Unpin,
    mut outgoing: impl Sink<Message> + Unpin,
    rooms: Rooms,
) {
    let joined = time::timeout(JOIN_TIMEOUT, async {
        loop {
            match incoming.next().await? {
                Ok(Message::Text(text)) => {
                    return Some(match decode(text.as_str()) {
                        Ok(ClientFrame::Join { room, name, member }) => {
                            rooms.join(room, name, member, unix_ms())
                        }
                        Ok(_) => Err("Join a room first"),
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

    let (mut session, welcome) = match joined {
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
            event = session.events.recv() => match event {
                Ok(frame) => {
                    if !send_frame(&mut outgoing, &frame).await {
                        break false;
                    }
                }
                Err(_) => break true, // Rejoining produces a fresh snapshot after lag.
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

pub(super) async fn send(outgoing: &mut (impl Sink<Message> + Unpin), message: Message) -> bool {
    matches!(
        time::timeout(WRITE_TIMEOUT, outgoing.send(message)).await,
        Ok(Ok(()))
    )
}

fn decode(text: &str) -> Result<ClientFrame, RoomError> {
    let frame = serde_json::from_str(text).map_err(|_| "Invalid room message")?;
    let valid = match &frame {
        ClientFrame::Join { room, name, member } => {
            (room.is_empty()
                || (room.len() == 6 && room.bytes().all(|b| CODE_ALPHABET.contains(&b))))
                && within(name, 30)
                && member.as_deref().is_none_or(|id| {
                    id.len() == 16
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
        }
        ClientFrame::Leave {} => true,
        ClientFrame::State {
            track, position, ..
        } => *position <= 86_400_000 && track.valid(),
        ClientFrame::Queue { tracks, .. } => {
            tracks.len() <= MAX_TRACKS && tracks.iter().all(Track::valid)
        }
        ClientFrame::Chat { text } => !text.is_empty() && within(text, 300),
    };
    if !valid {
        return Err("Invalid room message");
    }
    Ok(frame)
}

/// The schema allows these fields to be omitted, but rejects an explicit null.
pub(super) fn present_string<'de, D: Deserializer<'de>>(
    value: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(value).map(Some)
}

pub(super) fn within(text: &str, limit: usize) -> bool {
    text.chars().nth(limit).is_none()
}

pub(super) fn display_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Guest".into()
    } else {
        trimmed.into()
    }
}

fn fresh_id(
    generate: fn() -> Result<String, RoomError>,
    in_use: impl Fn(&str) -> bool,
) -> Result<String, RoomError> {
    for _ in 0..32 {
        let id = generate()?;
        if !in_use(&id) {
            return Ok(id);
        }
    }
    Err("Could not allocate a room identifier")
}

fn random_room_code() -> Result<String, RoomError> {
    let mut bytes = [0; 6];
    getrandom::fill(&mut bytes).map_err(|_| "Could not allocate a room identifier")?;
    Ok(bytes
        .into_iter()
        .map(|b| char::from(CODE_ALPHABET[usize::from(b & 31)]))
        .collect())
}

fn random_member_id() -> Result<String, RoomError> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|_| "Could not allocate a room identifier")?;
    Ok(format!("{:016x}", u64::from_be_bytes(bytes)))
}

pub(super) fn unix_ms() -> u64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    macro_rules! fixture {
        ($path:literal) => {
            include_str!(concat!("../../../../../protocol/fixtures/", $path, ".json"))
        };
    }

    fn join(
        rooms: &Rooms,
        code: &str,
        name: &str,
        member: Option<String>,
    ) -> (Session, ServerFrame) {
        let (session, welcome) = rooms
            .join(code.into(), name.into(), member, 1764370000500)
            .unwrap();
        (session, welcome)
    }

    fn wire(frame: &ServerFrame) -> Value {
        serde_json::to_value(frame).unwrap()
    }

    fn parse(frame: &str) -> ClientFrame {
        decode(frame).unwrap()
    }

    #[test]
    fn fixture_messages_and_welcome_match_the_wire_contract() {
        for frame in [
            fixture!("valid/together.join-code"),
            fixture!("valid/together.join-new"),
            fixture!("valid/together.leave"),
            fixture!("valid/together.state-client"),
            fixture!("valid/together.queue-client"),
            fixture!("valid/together.chat-client"),
        ] {
            parse(frame);
        }
        for frame in [
            fixture!("invalid/together.state-client-with-at"),
            fixture!("invalid/together.bad-room"),
            r#"{"type":"join","room":"","name":"","member":null}"#,
        ] {
            assert!(decode(frame).is_err());
        }

        let rooms = Rooms::default();
        let (mut host, welcome) = join(&rooms, "", "Shizu", None);
        let expected: Value =
            serde_json::from_str(fixture!("valid/together.welcome-empty-room")).unwrap();
        let mut actual = wire(&welcome);
        actual["room"] = expected["room"].clone();
        actual["member"] = expected["member"].clone();
        assert_eq!(actual, expected);

        for (input, output, at) in [
            (
                fixture!("valid/together.state-client"),
                fixture!("valid/together.state-hub"),
                1764370000000,
            ),
            (
                fixture!("valid/together.queue-client"),
                fixture!("valid/together.queue-hub"),
                1764370000000,
            ),
        ] {
            host.apply(parse(input), at).unwrap();
            let expected: Value = serde_json::from_str(output).unwrap();
            assert_eq!(wire(&host.events.try_recv().unwrap()), expected);
        }
        host.apply(parse(r#"{"type":"chat","text":"hi"}"#), 1764369990000)
            .unwrap();
        host.events.try_recv().unwrap();

        let (mut guest, welcome) = join(&rooms, &host.room, "Phone", None);
        let expected: Value = serde_json::from_str(fixture!("valid/together.welcome")).unwrap();
        let mut actual = wire(&welcome);
        actual["room"] = expected["room"].clone();
        actual["member"] = expected["member"].clone();
        assert_eq!(actual, expected);
        assert!(guest.events.try_recv().is_err());
        assert_eq!(
            wire(&host.events.try_recv().unwrap()),
            json!({"type":"members","members":["Shizu","Phone"]})
        );

        guest
            .apply(parse(fixture!("valid/together.chat-client")), 1764370001000)
            .unwrap();
        let chat: Value = serde_json::from_str(fixture!("valid/together.chat-hub")).unwrap();
        assert_eq!(wire(&host.events.try_recv().unwrap()), chat);
        assert_eq!(wire(&guest.events.try_recv().unwrap()), chat);
        guest
            .apply(parse(fixture!("valid/together.leave")), 0)
            .unwrap();
        drop(guest);
        let members: Value = serde_json::from_str(fixture!("valid/together.members")).unwrap();
        assert_eq!(wire(&host.events.try_recv().unwrap()), members);
    }

    #[test]
    fn resumes_dropped_sessions_without_replacing_live_members() {
        let rooms = Rooms::default();
        let (host, _) = join(&rooms, "", " <>\u{1} ", None);
        let code = host.room.clone();
        let id = host.member.clone();
        assert_eq!(host.name, "Guest");
        assert!(
            rooms
                .join(code.clone(), "Phone".into(), Some(id.clone()), 0)
                .is_err()
        );
        drop(host);
        let (mut resumed, welcome) = join(&rooms, &code, "Phone", Some(id.clone()));
        assert_eq!(wire(&welcome)["member"], id);
        resumed.apply(ClientFrame::Leave {}, 0).unwrap();
        drop(resumed);
        let (new, _) = join(&rooms, &code, "Phone", Some(id.clone()));
        assert_ne!(new.member, id);
    }

    #[test]
    fn caps_members_rooms_and_chat_and_expires_empty_rooms() {
        let rooms = Rooms::default();
        let (mut host, _) = join(&rooms, "", "Host", None);
        let code = host.room.clone();
        let guests: Vec<_> = (1..MAX_MEMBERS)
            .map(|_| join(&rooms, &code, "Guest", None).0)
            .collect();
        assert_eq!(
            rooms.join(code.clone(), "Extra".into(), None, 0).err(),
            Some("That room is full"),
        );
        drop(guests);

        for n in 0..=MAX_CHAT {
            host.apply(
                ClientFrame::Chat {
                    text: n.to_string(),
                },
                n as u64,
            )
            .unwrap();
        }
        let (guest, welcome) = join(&rooms, &code, "Guest", None);
        let ServerFrame::Welcome { chat, .. } = welcome else {
            panic!("expected welcome")
        };
        assert_eq!(chat.len(), MAX_CHAT);
        assert_eq!(chat.front().unwrap().text, "1");
        assert_eq!(chat.back().unwrap().text, "50");

        let other_rooms: Vec<_> = (1..MAX_ROOMS)
            .map(|_| join(&rooms, "", "Host", None).0)
            .collect();
        assert_eq!(
            rooms.join("".into(), "Host".into(), None, 0).err(),
            Some("Too many rooms"),
        );

        drop(host);
        drop(guest);
        rooms.0.lock().unwrap().get_mut(&code).unwrap().empty_since =
            Some(Instant::now() - ROOM_TTL);
        assert_eq!(
            rooms.join(code, "Guest".into(), None, 0).err(),
            Some("That room is closed"),
        );
        assert!(rooms.join("".into(), "Host".into(), None, 0).is_ok());
        drop(other_rooms);
    }

    #[test]
    fn validates_character_limits_and_track_source() {
        let chat = |n| json!({"type":"chat","text":"♪".repeat(n)}).to_string();
        assert!(decode(&chat(0)).is_err());
        assert!(decode(&chat(300)).is_ok());
        assert!(decode(&chat(301)).is_err());

        let mut state: Value =
            serde_json::from_str(fixture!("valid/together.state-client")).unwrap();
        state["position"] = json!(86_400_001);
        assert!(decode(&state.to_string()).is_err());
        state["position"] = json!(86_400_000);
        assert!(decode(&state.to_string()).is_ok());
        state["track"]["source"] = json!("sc");
        assert!(decode(&state.to_string()).is_err());

        state["track"]["source"] = json!("yt");
        let queue = |count| {
            json!({"type":"queue", "tracks":vec![state["track"].clone(); count], "index":0})
                .to_string()
        };
        assert!(decode(&queue(MAX_TRACKS)).is_ok());
        assert!(decode(&queue(MAX_TRACKS + 1)).is_err());
    }

    #[tokio::test]
    async fn socket_session_orders_welcome_and_closes_after_leave_or_failed_join() {
        use futures::channel::mpsc;
        use std::convert::Infallible;

        async fn receive(outgoing: &mut mpsc::Receiver<Message>) -> Message {
            time::timeout(Duration::from_secs(1), outgoing.next())
                .await
                .unwrap()
                .unwrap()
        }

        let rooms = Rooms::default();
        let route_rooms = rooms.clone();
        let _: axum::Router = axum::Router::new().route(
            "/api/together",
            axum::routing::get(move |ws: WebSocketUpgrade| async move { upgrade(ws, route_rooms) }),
        );
        let (mut incoming, frames) = mpsc::channel::<Result<Message, Infallible>>(4);
        let (replies, mut outgoing) = mpsc::channel(4);
        let socket = tokio::spawn(serve(frames, replies, rooms.clone()));
        for text in [
            fixture!("valid/together.join-new"),
            fixture!("valid/together.state-client"),
            fixture!("invalid/together.state-client-with-at"),
        ] {
            incoming
                .send(Ok(Message::Text(text.to_owned().into())))
                .await
                .unwrap();
        }
        let Message::Text(welcome) = receive(&mut outgoing).await else {
            panic!("expected welcome")
        };
        let welcome: Value = serde_json::from_str(welcome.as_str()).unwrap();
        assert_eq!(welcome["type"], "welcome");

        // Wait for both replies before requesting leave. A validation error may
        // be written before a buffered broadcast from the preceding message.
        let mut replies = Vec::new();
        for _ in 0..2 {
            let Message::Text(text) = receive(&mut outgoing).await else {
                panic!("expected text")
            };
            let value: Value = serde_json::from_str(text.as_str()).unwrap();
            replies.push(value);
        }
        let state = replies
            .iter()
            .find(|reply| reply["type"] == "state")
            .unwrap();
        assert_eq!(state["by"], "Shizu");
        assert!(state["at"].is_u64());
        assert!(replies.iter().any(|reply| reply["type"] == "error"));

        incoming
            .send(Ok(Message::Text(fixture!("valid/together.leave").into())))
            .await
            .unwrap();
        assert!(matches!(receive(&mut outgoing).await, Message::Close(_)));
        socket.await.unwrap();
        let room = welcome["room"].as_str().unwrap();
        assert!(rooms.0.lock().unwrap()[room].members.is_empty());

        let join = Message::Text(fixture!("valid/together.join-code").into());
        let frames = futures::stream::iter([Ok::<_, Infallible>(join)]);
        let (replies, mut outgoing) = mpsc::channel(4);
        serve(frames, replies, Rooms::default()).await;
        let Message::Text(error) = receive(&mut outgoing).await else {
            panic!("expected error")
        };
        let expected: Value = serde_json::from_str(fixture!("valid/together.error")).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(error.as_str()).unwrap(),
            expected
        );
        assert!(matches!(receive(&mut outgoing).await, Message::Close(_)));
    }
}
