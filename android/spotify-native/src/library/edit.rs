use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail, ensure};
use http::Method;
use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::{jboolean, jint};
use librespot_core::{Session, SpotifyUri};
use librespot_protocol::playlist4_external::{
    Add, ChangeInfo, Delta, Item, ListChanges, Op, Rem, SelectedListContent, SourceInfo, op::Kind,
    source_info::Client,
};
use protobuf::{Message, MessageField};

use super::proto::collection::{CollectionItem, WriteRequest};
use super::{active_session, collection_headers, list_page, next_offset, rootlist_path, runtime};

static UPDATE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

async fn set_saved(session: &Session, set: &str, uri: String, saved: bool) -> Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let sequence = UPDATE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let request = WriteRequest {
        username: session.username(),
        set: set.into(),
        items: vec![CollectionItem {
            uri,
            added_at: if saved { now.as_secs().try_into()? } else { 0 },
            is_removed: !saved,
            ..Default::default()
        }],
        client_update_id: format!(
            "hikari-{}-{}-{sequence}",
            now.as_nanos(),
            std::process::id()
        ),
        ..Default::default()
    };
    session
        .spclient()
        .request(
            &Method::POST,
            "/collection/v2/write",
            Some(collection_headers()),
            Some(&request.write_to_bytes()?),
        )
        .await?;
    Ok(())
}

pub(super) fn position(
    page: &SelectedListContent,
    uri: &str,
    occurrence: &mut usize,
) -> Result<Option<i32>> {
    for (index, item) in page.contents.items.iter().enumerate() {
        if item.uri() != uri {
            continue;
        }
        if *occurrence == 0 {
            return Ok(Some(
                page.contents
                    .pos()
                    .checked_add(index.try_into()?)
                    .context("Spotify playlist position is out of range")?,
            ));
        }
        *occurrence -= 1;
    }
    Ok(None)
}

pub(super) fn playlist_operation(uri: &str, remove_at: Option<i32>) -> Op {
    let items = vec![Item {
        uri: Some(uri.into()),
        ..Default::default()
    }];
    let mut op = Op::new();
    if let Some(index) = remove_at {
        op.set_kind(Kind::REM);
        op.rem = MessageField::some(Rem {
            from_index: Some(index),
            length: Some(1),
            items,
            items_as_key: Some(true),
            ..Default::default()
        });
    } else {
        op.set_kind(Kind::ADD);
        op.add = MessageField::some(Add {
            items,
            add_last: Some(true),
            ..Default::default()
        });
    }
    op
}

async fn edit_list(
    session: &Session,
    path: &str,
    rootlist: bool,
    uri: &str,
    saved: bool,
    mut occurrence: usize,
) -> Result<()> {
    let mut offset = 0;
    let mut page = list_page(session, path, offset, rootlist).await?;
    let revision = page
        .revision
        .clone()
        .filter(|bytes| !bytes.is_empty())
        .context("Spotify did not return a playlist revision")?;

    let found = loop {
        ensure!(
            page.revision.as_ref() == Some(&revision)
                && usize::try_from(page.contents.pos()).ok() == Some(offset),
            "Spotify playlist changed while it was being read"
        );
        if let Some(index) = position(&page, uri, &mut occurrence)? {
            break Some(index);
        }
        if !page.contents.truncated() {
            break None;
        }
        offset = next_offset(&page, offset)?;
        page = list_page(session, path, offset, rootlist).await?;
    };

    if saved == found.is_some() {
        return Ok(());
    }

    let nonce = (RandomState::new().hash_one(&revision) >> 1) as i64;
    let changes = ListChanges {
        base_revision: Some(revision),
        deltas: vec![Delta {
            ops: vec![playlist_operation(uri, found)],
            info: MessageField::some(ChangeInfo {
                source: MessageField::some(SourceInfo {
                    client: Some(Client::CLIENT.into()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }],
        want_resulting_revisions: Some(true),
        nonces: vec![nonce],
        ..Default::default()
    };
    let endpoint = format!("{path}/changes");
    let raw = session
        .spclient()
        .request_with_protobuf(&Method::POST, &endpoint, None, &changes)
        .await?;
    let reply = SelectedListContent::parse_from_bytes(&raw)?;
    ensure!(
        !reply.changes_require_resync() && !reply.multiple_heads(),
        "Spotify playlist changed. Refresh and try again"
    );
    Ok(())
}

fn item_uri(value: &str) -> Result<SpotifyUri> {
    let mut parts = value.split(':');
    ensure!(parts.next() == Some("spotify"), "Invalid Spotify URI");
    ensure!(
        matches!(
            parts.next(),
            Some("track" | "album" | "artist" | "playlist")
        ),
        "Unsupported Spotify item"
    );
    let id = parts.next().context("Missing Spotify item ID")?;
    ensure!(
        parts.next().is_none()
            && id.len() == 22
            && id.bytes().all(|byte| byte.is_ascii_alphanumeric()),
        "Invalid Spotify item ID"
    );
    Ok(SpotifyUri::from_uri(value)?)
}

async fn edit(uri: String, playlist: Option<String>, occurrence: usize, saved: bool) -> Result<()> {
    let item = item_uri(&uri)?;
    let session = active_session().await?;
    if let Some(playlist) = playlist {
        let SpotifyUri::Playlist { id, .. } = item_uri(&playlist)? else {
            bail!("Choose a Spotify playlist");
        };
        ensure!(
            matches!(item, SpotifyUri::Track { .. }),
            "Choose a Spotify track"
        );
        let path = format!("/playlist/v2/playlist/{}", id.to_base62()?);
        return edit_list(&session, &path, false, &uri, saved, occurrence).await;
    }
    match item {
        SpotifyUri::Track { .. } | SpotifyUri::Album { .. } => {
            set_saved(&session, "collection", uri, saved).await
        }
        SpotifyUri::Artist { .. } => set_saved(&session, "artist", uri, saved).await,
        SpotifyUri::Playlist { .. } => {
            edit_list(&session, &rootlist_path(&session), true, &uri, saved, 0).await
        }
        _ => bail!("Unsupported Spotify library item"),
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_shizum4_hikarimusic_android_spotify_SpotifyNative_editLibrary(
    mut env: JNIEnv,
    _: JObject,
    uri: JString,
    playlist: JString,
    occurrence: jint,
    saved: jboolean,
) {
    let result = (|| -> Result<()> {
        let uri = env.get_string(&uri)?.into();
        let playlist = (!playlist.is_null())
            .then(|| env.get_string(&playlist).map(String::from))
            .transpose()?;
        let occurrence = usize::try_from(occurrence)?;
        runtime()?.block_on(async {
            tokio::time::timeout(
                Duration::from_secs(30),
                edit(uri, playlist, occurrence, saved != 0),
            )
            .await
        })??;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = env.throw_new("java/io/IOException", error.to_string());
    }
}
