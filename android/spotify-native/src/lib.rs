use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::{jbyteArray, jint, jlong, jstring};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::{Session, SessionConfig, SpotifyUri};
use librespot_metadata::{Metadata, Track};
use librespot_playback::audio_backend::{Sink, SinkError, SinkResult};
use librespot_playback::config::{Bitrate, PlayerConfig};
use librespot_playback::convert::Converter;
use librespot_playback::decoder::AudioPacket;
use librespot_playback::mixer::NoOpVolume;
use librespot_playback::player::{Player, PlayerEvent};
use serde::Serialize;
use tokio::runtime::Runtime;

static RUNTIME: LazyLock<Result<Runtime, std::io::Error>> = LazyLock::new(Runtime::new);
static SESSION: tokio::sync::Mutex<Option<Session>> = tokio::sync::Mutex::const_new(None);
static STREAMS: LazyLock<Mutex<HashMap<i64, Reader>>> = LazyLock::new(Mutex::default);
static NEXT_STREAM: AtomicI64 = AtomicI64::new(1);

fn runtime() -> Result<&'static Runtime> {
    RUNTIME.as_ref().map_err(|error| anyhow::anyhow!("{error}"))
}

async fn active_session() -> Result<Session> {
    SESSION
        .lock()
        .await
        .as_ref()
        .filter(|session| !session.is_invalid())
        .cloned()
        .context("Connect a Spotify Premium account first")
}

async fn connect(cache_dir: &Path, client_id: String, token: Option<String>) -> Result<String> {
    let mut current = SESSION.lock().await;
    if token.is_none()
        && let Some(session) = current.as_ref().filter(|session| !session.is_invalid())
    {
        return Ok(session.username());
    }
    let cache = Cache::new(Some(cache_dir), None, None, None)?;
    let credentials = match token {
        Some(token) => Credentials::with_access_token(token),
        None => match cache.credentials() {
            Some(credentials) => credentials,
            None => return Ok(String::new()),
        },
    };
    let config = SessionConfig {
        client_id,
        ..Default::default()
    };
    let session = Session::new(config, Some(cache));
    tokio::time::timeout(Duration::from_secs(20), session.connect(credentials, false)).await??;
    let product = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(product) = session.user_data().attributes.get("type") {
                break product.clone();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .context("Spotify did not confirm the account type")?;
    ensure!(product == "premium", "Spotify Premium is required");
    let user = session.username();
    let auth_data = session.auth_data();
    ensure!(
        !auth_data.is_empty(),
        "Spotify did not return reusable credentials"
    );
    if let Some(cache) = session.cache() {
        cache.save_credentials(&Credentials {
            username: Some(user.clone()),
            auth_type: librespot_protocol::authentication::AuthenticationType::AUTHENTICATION_STORED_SPOTIFY_CREDENTIALS,
            auth_data,
        });
    }
    if let Some(old) = current.replace(session) {
        old.shutdown();
    }
    Ok(user)
}

#[derive(Serialize)]
struct Song {
    id: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: i32,
    explicit: bool,
    cover: Option<String>,
}

async fn song(session: &Session, uri: &SpotifyUri) -> Result<Song> {
    let track = Track::get(session, uri).await?;
    let cover = track
        .album
        .covers
        .iter()
        .max_by_key(|image| image.width)
        .and_then(|image| image.id.to_base16().ok())
        .map(|id| format!("https://i.scdn.co/image/{id}"));
    Ok(Song {
        id: uri.to_id()?,
        title: track.name,
        artist: track
            .artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        album: track.album.name,
        duration_ms: track.duration,
        explicit: track.is_explicit,
        cover,
    })
}

async fn search(query: String) -> Result<String> {
    let session = active_session().await?;
    let query = query
        .split_whitespace()
        .map(|word| {
            percent_encoding::utf8_percent_encode(word, percent_encoding::NON_ALPHANUMERIC)
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("+");
    context_songs(session, &format!("spotify:search:{query}"), 20).await
}

async fn context_songs(session: Session, uri: &str, limit: usize) -> Result<String> {
    let context = session.spclient().get_context(uri).await?;
    let uris: Vec<_> = context
        .pages
        .into_iter()
        .flat_map(|page| page.tracks)
        .filter_map(|track| track.uri)
        .filter(|uri| uri.starts_with("spotify:track:"))
        .take(limit)
        .collect();
    let mut songs = Vec::with_capacity(uris.len());
    for (batch, uris) in uris.chunks(8).enumerate() {
        let mut requests = tokio::task::JoinSet::new();
        for (index, uri) in uris.iter().enumerate() {
            let session = session.clone();
            let uri = SpotifyUri::from_uri(uri)?;
            requests.spawn(async move {
                Ok::<_, anyhow::Error>((batch * 8 + index, song(&session, &uri).await?))
            });
        }
        while let Some(result) = requests.join_next().await {
            songs.push(result??);
        }
    }
    songs.sort_by_key(|(index, _)| *index);
    Ok(serde_json::to_string(
        &songs.into_iter().map(|(_, song)| song).collect::<Vec<_>>(),
    )?)
}

enum Chunk {
    Audio(Vec<u8>),
    End,
    Error(&'static str),
}

struct PcmSink(SyncSender<Chunk>);

impl Sink for PcmSink {
    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        let samples = packet
            .samples()
            .map_err(|err| SinkError::OnWrite(err.to_string()))?;
        let pcm = converter
            .f64_to_s16(samples)
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        self.0
            .send(Chunk::Audio(pcm))
            .map_err(|err| SinkError::OnWrite(err.to_string()))
    }
}

struct Reader {
    // Drop the receiver before Player joins its worker, which may be pacing on a full queue.
    pcm: Arc<Mutex<Receiver<Chunk>>>,
    _player: Arc<Player>,
}

async fn open(id: String, at: u32) -> Result<i64> {
    let session = active_session().await?;
    let uri = SpotifyUri::from_uri(&format!("spotify:track:{id}"))?;
    let config = PlayerConfig {
        bitrate: Bitrate::Bitrate320,
        gapless: false,
        ..Default::default()
    };
    let (tx, rx) = sync_channel(8);
    let sink = tx.clone();
    let player = Player::new(config, session, Box::new(NoOpVolume), move || {
        Box::new(PcmSink(sink))
    });
    let mut events = player.get_player_event_channel();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            let chunk = match event {
                PlayerEvent::EndOfTrack { .. } => Chunk::End,
                PlayerEvent::Unavailable { denied: true, .. } => {
                    Chunk::Error("Spotify refused audio for this account")
                }
                PlayerEvent::Unavailable { .. } => {
                    Chunk::Error("Spotify could not load this track")
                }
                _ => continue,
            };
            let _ = tokio::task::spawn_blocking(move || tx.send(chunk)).await;
            return;
        }
    });
    player.load(uri, true, at);
    let index = NEXT_STREAM.fetch_add(1, Ordering::Relaxed);
    STREAMS.lock().unwrap().insert(
        index,
        Reader {
            pcm: Arc::new(Mutex::new(rx)),
            _player: player,
        },
    );
    Ok(index)
}

fn java_error(env: &mut JNIEnv, result: Result<jstring>) -> jstring {
    match result {
        Ok(value) => value,
        Err(error) => {
            let _ = env.throw_new("java/io/IOException", error.to_string());
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_connect(
    mut env: JNIEnv,
    _: JObject,
    directory: JString,
    client_id: JString,
    token: JString,
) -> jstring {
    let result = (|| {
        let directory: String = env.get_string(&directory)?.into();
        let client_id: String = env.get_string(&client_id)?.into();
        let token = (!token.is_null())
            .then(|| env.get_string(&token).map(String::from))
            .transpose()?;
        let user = runtime()?.block_on(connect(Path::new(&directory), client_id, token))?;
        Ok(env.new_string(user)?.into_raw())
    })();
    java_error(&mut env, result)
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_disconnect(
    _env: JNIEnv,
    _: JObject,
) {
    if let Ok(runtime) = runtime() {
        runtime.block_on(async {
            if let Some(session) = SESSION.lock().await.take() {
                session.shutdown();
            }
        });
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_search(
    mut env: JNIEnv,
    _: JObject,
    query: JString,
) -> jstring {
    let result = (|| {
        let query: String = env.get_string(&query)?.into();
        let songs = runtime()?.block_on(async {
            tokio::time::timeout(Duration::from_secs(12), search(query)).await
        })??;
        Ok(env.new_string(songs)?.into_raw())
    })();
    java_error(&mut env, result)
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_collection(
    mut env: JNIEnv,
    _: JObject,
    uri: JString,
) -> jstring {
    let result = (|| {
        let uri: String = env.get_string(&uri)?.into();
        let songs = runtime()?.block_on(async {
            let session = active_session().await?;
            tokio::time::timeout(Duration::from_secs(25), context_songs(session, &uri, 100)).await?
        })?;
        Ok(env.new_string(songs)?.into_raw())
    })();
    java_error(&mut env, result)
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_track(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
) -> jstring {
    let result = (|| {
        let id: String = env.get_string(&id)?.into();
        let track = runtime()?.block_on(async {
            let session = active_session().await?;
            let uri = SpotifyUri::from_uri(&format!("spotify:track:{id}"))?;
            tokio::time::timeout(Duration::from_secs(12), song(&session, &uri)).await?
        })?;
        Ok(env.new_string(serde_json::to_string(&track)?)?.into_raw())
    })();
    java_error(&mut env, result)
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_open(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
    position_ms: jint,
) -> jlong {
    let result: Result<i64> = (|| {
        let id: String = env.get_string(&id)?.into();
        runtime()?.block_on(open(id, position_ms.max(0) as u32))
    })();
    result.unwrap_or_else(|error| {
        let _ = env.throw_new("java/io/IOException", error.to_string());
        0
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_read(
    mut env: JNIEnv,
    _: JObject,
    handle: jlong,
) -> jbyteArray {
    let result: Result<jbyteArray> = (|| {
        let pcm = STREAMS
            .lock()
            .unwrap()
            .get(&handle)
            .context("Spotify stream closed")?
            .pcm
            .clone();
        let chunk = pcm.lock().unwrap().recv_timeout(Duration::from_secs(14))?;
        match chunk {
            Chunk::Audio(bytes) => Ok(env.byte_array_from_slice(&bytes)?.into_raw()),
            Chunk::End => Ok(std::ptr::null_mut()),
            Chunk::Error(reason) => anyhow::bail!("{reason}"),
        }
    })();
    result.unwrap_or_else(|error| {
        let _ = env.throw_new("java/io/IOException", error.to_string());
        std::ptr::null_mut()
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_close(
    _env: JNIEnv,
    _: JObject,
    handle: jlong,
) {
    let stream = STREAMS.lock().unwrap().remove(&handle);
    drop(stream);
}

mod library;
