use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use http::header::{ACCEPT, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, Method};
use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::jstring;
use librespot_core::{Session, SpotifyId, SpotifyUri};
use librespot_metadata::{Album, Metadata};
use librespot_protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot_protocol::extension_kind::ExtensionKind;
use librespot_protocol::metadata::{Album as AlbumMessage, Artist, Track};
use librespot_protocol::playlist4_external::SelectedListContent;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use protobuf::{EnumOrUnknown, Message};
use serde::Serialize;

use super::{Song, active_session, java_error, runtime};

mod edit;

mod proto {
    include!(concat!(env!("OUT_DIR"), "/spotify_collection/mod.rs"));
}
use proto::collection::{PageRequest, PageResponse};

const PAGE_SIZE: usize = 300;
const TRACK: &str = "spotify:track:";
const PLAYLIST: &str = "spotify:playlist:";
const ALBUM: &str = "spotify:album:";
const ARTIST: &str = "spotify:artist:";

#[derive(Serialize)]
struct Entry {
    uri: String,
    title: Option<String>,
    can_edit: bool,
}

async fn saved(session: &Session, set: &str, prefix: &str) -> Result<Vec<String>> {
    let mut uris = Vec::new();
    let mut tokens = HashSet::new();
    let mut request = PageRequest {
        username: session.username(),
        set: set.into(),
        limit: PAGE_SIZE as i32,
        ..Default::default()
    };
    loop {
        let raw = session
            .spclient()
            .request(
                &Method::POST,
                "/collection/v2/paging",
                Some(collection_headers()),
                Some(&request.write_to_bytes()?),
            )
            .await?;
        let page = PageResponse::parse_from_bytes(&raw)?;
        uris.extend(page.items.into_iter().filter_map(|item| {
            (!item.is_removed && item.uri.starts_with(prefix)).then_some(item.uri)
        }));
        if page.next_page_token.is_empty() {
            break;
        }
        ensure!(
            tokens.insert(page.next_page_token.clone()),
            "Spotify repeated a collection page"
        );
        request.pagination_token = page.next_page_token;
    }
    Ok(uris)
}

fn collection_headers() -> HeaderMap {
    let content = HeaderValue::from_static("application/vnd.collection-v2.spotify.proto");
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, content.clone());
    headers.insert(CONTENT_TYPE, content);
    headers
}

fn append_playlists(
    page: &SelectedListContent,
    username: &str,
    seen: &mut HashSet<String>,
    entries: &mut Vec<Entry>,
) {
    entries.extend(
        page.contents
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let uri = item.uri();
                if !uri.starts_with(PLAYLIST) || !seen.insert(uri.to_owned()) {
                    return None;
                }
                let meta = page.contents.meta_items.get(index);
                let title = meta
                    .map(|item| item.attributes.name())
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned);
                Some(Entry {
                    uri: uri.into(),
                    title,
                    can_edit: meta
                        .and_then(|item| {
                            item.capabilities.can_edit_items.or_else(|| {
                                item.owner_username.as_ref().map(|owner| owner == username)
                            })
                        })
                        .unwrap_or(true),
                })
            }),
    );
}

async fn playlists(session: &Session) -> Result<Vec<Entry>> {
    let path = rootlist_path(session);
    let username = session.username();
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut offset = 0;
    loop {
        let page = list_page(session, &path, offset, true).await?;
        append_playlists(&page, &username, &mut seen, &mut entries);
        if !page.contents.truncated() {
            return Ok(entries);
        }
        offset = next_offset(&page, offset)?;
    }
}

fn rootlist_path(session: &Session) -> String {
    let user = session.username();
    let user = utf8_percent_encode(&user, NON_ALPHANUMERIC);
    format!("/playlist/v2/user/{user}/rootlist")
}

async fn list_page(
    session: &Session,
    path: &str,
    offset: usize,
    rootlist: bool,
) -> Result<SelectedListContent> {
    let mut endpoint = format!("{path}?from={offset}&length={PAGE_SIZE}");
    if rootlist {
        endpoint.push_str("&decorate=revision,attributes,length,owner,capabilities,status_code");
    }
    let raw = session
        .spclient()
        .request(&Method::GET, &endpoint, None, None)
        .await?;
    SelectedListContent::parse_from_bytes(&raw).context("Could not read Spotify playlist data")
}

fn next_offset(page: &SelectedListContent, offset: usize) -> Result<usize> {
    ensure!(
        usize::try_from(page.contents.pos()).ok() == Some(offset)
            && !page.contents.items.is_empty(),
        "Spotify did not advance the playlist page"
    );
    Ok(offset + page.contents.items.len())
}

async fn playlist_tracks(session: &Session, id: SpotifyId) -> Result<Vec<String>> {
    let path = format!("/playlist/v2/playlist/{}", id.to_base62()?);
    let mut tracks = Vec::new();
    let mut offset = 0;
    loop {
        let page = list_page(session, &path, offset, false).await?;
        tracks.extend(page.contents.items.iter().filter_map(|item| {
            let uri = item.uri();
            uri.starts_with(TRACK).then(|| uri.to_owned())
        }));
        if !page.contents.truncated() {
            return Ok(tracks);
        }
        offset = next_offset(&page, offset)?;
    }
}

async fn metadata<T: Message>(
    session: &Session,
    uris: &[String],
    kind: ExtensionKind,
) -> Result<HashMap<String, T>> {
    let mut known = HashMap::new();
    for batch in uris.chunks(PAGE_SIZE) {
        let request = BatchedEntityRequest {
            entity_request: batch
                .iter()
                .map(|uri| EntityRequest {
                    entity_uri: uri.clone(),
                    query: vec![ExtensionQuery {
                        extension_kind: EnumOrUnknown::new(kind),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let response = session.spclient().get_extended_metadata(request).await?;
        for item in response
            .extended_metadata
            .into_iter()
            .flat_map(|array| array.extension_data)
        {
            if !item.extension_data.value.is_empty() {
                known.insert(
                    item.entity_uri,
                    T::parse_from_bytes(&item.extension_data.value)?,
                );
            }
        }
    }
    Ok(known)
}

async fn named_entries<T: Message>(
    session: &Session,
    set: &str,
    prefix: &str,
    kind: ExtensionKind,
    title: impl Fn(&T) -> &str,
) -> Result<Vec<Entry>> {
    let uris = saved(session, set, prefix).await?;
    let mut known = metadata(session, &uris, kind).await?;
    let mut seen = HashSet::new();
    Ok(uris
        .into_iter()
        .filter_map(|uri| {
            if !seen.insert(uri.clone()) {
                return None;
            }
            let title = known
                .remove(&uri)
                .map(|item| title(&item).to_owned())
                .filter(|name| !name.is_empty());
            Some(Entry {
                uri,
                title,
                can_edit: false,
            })
        })
        .collect())
}

async fn songs(session: &Session, uris: &[String]) -> Result<Vec<Song>> {
    let known = metadata::<Track>(session, uris, ExtensionKind::TRACK_V4).await?;
    Ok(uris
        .iter()
        .filter_map(|uri| {
            let track = known.get(uri)?;
            let album = &track.album;
            let cover = album
                .cover_group
                .image
                .iter()
                .find(|image| image.has_file_id())
                .map(|image| {
                    let id: String = image
                        .file_id()
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect();
                    format!("https://i.scdn.co/image/{id}")
                });
            Some(Song {
                id: uri.strip_prefix(TRACK)?.into(),
                title: track.name().into(),
                artist: track
                    .artist
                    .iter()
                    .map(|artist| artist.name())
                    .collect::<Vec<_>>()
                    .join(", "),
                album: album.name().into(),
                duration_ms: track.duration(),
                explicit: track.explicit(),
                cover,
            })
        })
        .collect())
}

async fn artist_tracks(session: &Session, uri: String) -> Result<Vec<String>> {
    let known = metadata::<Artist>(
        session,
        std::slice::from_ref(&uri),
        ExtensionKind::ARTIST_V4,
    )
    .await?;
    let artist = known
        .get(&uri)
        .context("Spotify did not return the artist")?;
    Ok(artist
        .top_track
        .iter()
        .find(|tracks| tracks.country() == session.country())
        .or_else(|| {
            artist
                .top_track
                .iter()
                .find(|tracks| tracks.country().is_empty())
        })
        .into_iter()
        .flat_map(|tracks| &tracks.track)
        .filter_map(|track| SpotifyId::from_raw(track.gid()).ok()?.to_base62().ok())
        .map(|id| format!("{TRACK}{id}"))
        .collect())
}

async fn load(view: String) -> Result<String> {
    let session = active_session().await?;
    let uris = match view.as_str() {
        "playlists" => return Ok(serde_json::to_string(&playlists(&session).await?)?),
        "albums" => {
            return Ok(serde_json::to_string(
                &named_entries::<AlbumMessage>(
                    &session,
                    "collection",
                    ALBUM,
                    ExtensionKind::ALBUM_V4,
                    AlbumMessage::name,
                )
                .await?,
            )?);
        }
        "artists" => {
            return Ok(serde_json::to_string(
                &named_entries::<Artist>(
                    &session,
                    "artist",
                    ARTIST,
                    ExtensionKind::ARTIST_V4,
                    Artist::name,
                )
                .await?,
            )?);
        }
        "liked" => saved(&session, "collection", TRACK).await?,
        uri => match SpotifyUri::from_uri(uri)? {
            SpotifyUri::Playlist { id, .. } => playlist_tracks(&session, id).await?,
            album @ SpotifyUri::Album { .. } => Album::get(&session, &album)
                .await?
                .tracks()
                .filter_map(|track| track.to_uri().ok())
                .collect(),
            SpotifyUri::Artist { .. } => artist_tracks(&session, view).await?,
            _ => bail!("Unsupported Spotify library view"),
        },
    };
    Ok(serde_json::to_string(&songs(&session, &uris).await?)?)
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_library(
    mut env: JNIEnv,
    _: JObject,
    view: JString,
) -> jstring {
    let result = (|| {
        let view = env.get_string(&view)?.into();
        let data = runtime()?.block_on(async {
            tokio::time::timeout(Duration::from_secs(60), load(view)).await
        })??;
        Ok(env.new_string(data)?.into_raw())
    })();
    java_error(&mut env, result)
}

#[cfg(test)]
mod tests;
