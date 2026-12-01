// SPDX-License-Identifier: GPL-3.0-only

//! Signed-out SoundCloud search and audio using the public web client.

mod audio;
mod http;
mod wire;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use reqwest::Url;
use tokio::sync::Semaphore;

use crate::downloads::Download;
use crate::{Album, AlbumDetail, Artist, ArtistProfile, SavedArtist, Track};

use self::http::{Host, Http};
use self::wire::{
    ALBUM_PREFIX, AlbumSearch, PublicAlbum, PublicTrack, Resolved, Search, USER_PREFIX, User,
    UserSearch, track_number,
};

const SEARCH_LIMIT: usize = 25;
const SHARE_CACHE_LIMIT: usize = 256;

pub fn is_public_link(url: &str) -> bool {
    http::is_public_link(url)
}

pub fn is_track_id(id: &str) -> bool {
    track_number(id).is_ok()
}

pub fn is_album_id(id: &str) -> bool {
    id.strip_prefix(ALBUM_PREFIX)
        .and_then(|number| number.parse::<u64>().ok())
        .is_some()
}

pub fn is_artist_id(id: &str) -> bool {
    artist_number(id).is_some()
}

pub fn artist_name_key(name: &str) -> String {
    let key = name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    key.strip_suffix(" - topic").unwrap_or(&key).to_owned()
}

fn artist_number(id: &str) -> Option<u64> {
    id.strip_prefix(USER_PREFIX)?.parse().ok()
}

pub enum LinkDestination {
    Track(Box<Track>),
    Album(String),
    Artist(String),
}

pub struct SoundCloudClient {
    http: Arc<Http>,
    audio_slots: Arc<Semaphore>,
    shares: Mutex<VecDeque<(String, String)>>,
}

impl SoundCloudClient {
    pub fn new() -> Self {
        Self {
            http: Arc::new(Http::new()),
            audio_slots: Arc::new(Semaphore::new(2)),
            shares: Mutex::default(),
        }
    }

    pub async fn search(&self, query: &str) -> Result<Vec<Track>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        ensure!(query.len() <= 512, "SoundCloud search query is too long");
        let limit = SEARCH_LIMIT.to_string();
        let result: Search = tokio::time::timeout(
            Duration::from_secs(25),
            self.http
                .api("search/tracks", &[("q", query), ("limit", &limit)]),
        )
        .await
        .context("SoundCloud search timed out")??;
        Ok(result
            .collection
            .iter()
            .take(SEARCH_LIMIT)
            .filter_map(|raw| self.map_track(raw))
            .collect())
    }

    pub async fn search_albums(&self, query: &str) -> Result<Vec<Album>> {
        let result: AlbumSearch = tokio::time::timeout(
            Duration::from_secs(25),
            self.http
                .api("search/albums", &[("q", query), ("limit", "12")]),
        )
        .await
        .context("SoundCloud album search timed out")??;
        Ok(result
            .collection
            .iter()
            .filter_map(|raw| self.map_album(raw))
            .collect())
    }

    pub async fn search_artists(&self, query: &str) -> Result<Vec<SavedArtist>> {
        let result: UserSearch = self
            .http
            .api("search/users", &[("q", query), ("limit", "10")])
            .await?;
        Ok(result
            .collection
            .into_iter()
            .filter_map(|user| {
                let id = user.local_id()?;
                self.remember_share(&id, user.permalink_url.as_deref());
                Some(SavedArtist {
                    id,
                    cover: user.cover(),
                    name: user.username?,
                    added_at: None,
                })
            })
            .collect())
    }

    async fn user(&self, id: &str) -> Result<User> {
        let number = artist_number(id).context("invalid SoundCloud user id")?;
        let user: User = self.http.api(&format!("users/{number}"), &[]).await?;
        self.remember_share(id, user.permalink_url.as_deref());
        Ok(user)
    }

    pub async fn artist_profile(&self, id: &str) -> Result<ArtistProfile> {
        let user = self.user(id).await?;
        Ok(ArtistProfile {
            cover_large: user.cover(),
            name: user.username.context("SoundCloud user has no name")?,
            biography: user.description,
        })
    }

    pub async fn artist(&self, id: &str) -> Result<Artist> {
        let number = artist_number(id).context("invalid SoundCloud user id")?;
        let sets_path = format!("users/{number}/playlists");
        let tracks_path = format!("users/{number}/tracks");
        let params = [("limit", "200")];
        let (profile, sets, tracks): (_, Result<AlbumSearch>, Result<Search>) = tokio::join!(
            self.artist_profile(id),
            self.http.api(&sets_path, &params),
            self.http.api(&tracks_path, &params),
        );
        let profile = profile?;
        Ok(Artist {
            name: profile.name,
            cover_large: profile.cover_large,
            biography: profile.biography,
            monthly_listeners: None,
            albums: sets?
                .collection
                .iter()
                .filter_map(|raw| self.map_album(raw))
                .collect(),
            top_tracks: tracks
                .map(|tracks| {
                    tracks
                        .collection
                        .iter()
                        .filter_map(|raw| self.map_track(raw))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    pub async fn album(&self, id: &str) -> Result<AlbumDetail> {
        let number: u64 = id
            .strip_prefix(ALBUM_PREFIX)
            .context("invalid SoundCloud album id")?
            .parse()?;
        let raw: PublicAlbum = self.http.api(&format!("playlists/{number}"), &[]).await?;
        let mut album = self
            .map_album(&raw)
            .context("SoundCloud album has no title")?;
        let missing = raw
            .tracks
            .iter()
            .filter(|track| track.track().is_none())
            .filter_map(|track| track.id)
            .collect::<Vec<_>>();
        let mut filled = std::collections::HashMap::new();
        for chunk in missing.chunks(50) {
            let ids = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let tracks: Vec<PublicTrack> = self.http.api("tracks", &[("ids", &ids)]).await?;
            filled.extend(
                tracks
                    .into_iter()
                    .filter_map(|track| Some((track.id?, self.map_track(&track)?))),
            );
        }
        let tracks: Vec<_> = raw
            .tracks
            .iter()
            .filter_map(|raw| self.map_track(raw).or_else(|| filled.remove(&raw.id?)))
            .enumerate()
            .map(|(index, mut track)| {
                track.album = album.name.clone();
                track.album_id = Some(album.id.clone());
                track.track_number = (index + 1) as u32;
                track
            })
            .collect();
        if album.cover.is_none() {
            album.cover = tracks.first().and_then(|track| track.cover.clone());
            album.cover_large = album.cover.clone();
        }
        Ok(AlbumDetail { album, tracks })
    }

    pub(crate) async fn resolve_share_url(&self, id: &str) -> Option<String> {
        if let Some(url) = self.share_url(id) {
            return Some(url);
        }
        if is_album_id(id) {
            let number = id.strip_prefix(ALBUM_PREFIX)?;
            let raw: PublicAlbum = self
                .http
                .api(&format!("playlists/{number}"), &[])
                .await
                .ok()?;
            self.map_album(&raw)?;
        } else if is_artist_id(id) {
            self.user(id).await.ok()?;
        } else {
            self.track(id).await.ok()?;
        }
        self.share_url(id)
    }

    pub async fn resolve(&self, link: &str) -> Result<LinkDestination> {
        tokio::time::timeout(Duration::from_secs(40), async {
            let mut url = self.http.canonical_link(link).await?;
            // Set links can carry title words past the stored slug; retry with trailing words dropped.
            let resolved: Resolved = loop {
                match self.http.api("resolve", &[("url", url.as_str())]).await {
                    Ok(resolved) => break resolved,
                    Err(error) => match shorten_set_slug(&url) {
                        Some(shorter) => url = shorter,
                        None => return Err(error),
                    },
                }
            };
            match resolved {
                Resolved::Track(raw) => self
                    .map_track(&raw)
                    .map(Box::new)
                    .map(LinkDestination::Track)
                    .context("SoundCloud link does not lead to a full public track"),
                Resolved::Playlist(raw) => self
                    .map_album(&raw)
                    .map(|album| LinkDestination::Album(album.id))
                    .context("SoundCloud set has no title"),
                Resolved::User(raw) => raw
                    .local_id()
                    .map(LinkDestination::Artist)
                    .context("SoundCloud user has no id"),
            }
        })
        .await
        .context("SoundCloud link resolution timed out")?
    }

    pub async fn track(&self, id: &str) -> Result<Track> {
        let raw = tokio::time::timeout(Duration::from_secs(25), self.raw_track(id))
            .await
            .context("SoundCloud track lookup timed out")??;
        self.map_track(&raw)
            .context("SoundCloud track has no full public stream")
    }

    pub async fn download(&self, id: &str) -> Result<Download> {
        self.download_with_progress(id, &|_, _| {}).await
    }

    pub(crate) async fn download_with_progress(
        &self,
        id: &str,
        progress: &crate::downloads::Progress<'_>,
    ) -> Result<Download> {
        self.fetch_download(id, progress).await
    }

    pub(crate) fn share_url(&self, id: &str) -> Option<String> {
        self.shares
            .lock()
            .ok()?
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, url)| url.clone())
    }

    async fn raw_track(&self, id: &str) -> Result<PublicTrack> {
        let number = track_number(id)?;
        let raw: PublicTrack = self.http.api(&format!("tracks/{number}"), &[]).await?;
        ensure!(
            raw.id == Some(number),
            "SoundCloud returned a different track"
        );
        Ok(raw)
    }

    fn map_track(&self, raw: &PublicTrack) -> Option<Track> {
        let track = raw.track()?;
        self.remember_share(track.id.as_deref()?, raw.permalink_url.as_deref());
        Some(track)
    }

    fn map_album(&self, raw: &PublicAlbum) -> Option<Album> {
        let album = raw.map()?;
        let share = raw.share_url().or_else(|| raw.permalink_url.clone());
        self.remember_share(&album.id, share.as_deref());
        Some(album)
    }

    fn remember_share(&self, id: &str, url: Option<&str>) {
        if let Some(url) = url
            && let Ok(mut url) = Host::Link.parse(url)
            && let Ok(mut shares) = self.shares.lock()
        {
            url.set_query(None);
            url.set_fragment(None);
            shares.retain(|(known, _)| known != id);
            shares.push_front((id.to_owned(), url.into()));
            shares.truncate(SHARE_CACHE_LIMIT);
        }
    }
}

fn shorten_set_slug(url: &Url) -> Option<Url> {
    let segments: Vec<_> = url.path_segments()?.collect();
    if segments.len() < 2 || segments[segments.len() - 2] != "sets" {
        return None;
    }
    let shorter = segments.last()?.rsplit_once('-')?.0;
    let mut next = url.clone();
    next.path_segments_mut().ok()?.pop().push(shorter);
    Some(next)
}

impl Default for SoundCloudClient {
    fn default() -> Self {
        Self::new()
    }
}

/// One result list from both catalogs: a SoundCloud upload of a song YouTube also has is
/// dropped (YouTube streams it at its own quality and has its album and artist pages), unless
/// YouTube marks its copy unplayable, then the SoundCloud one takes its place. The rest of
/// SoundCloud is woven in after every second YouTube result, so it is not all at the bottom.
/// Previews (30 s snippets) never get here: `wire` refuses tracks without a full stream.
pub fn blend(youtube: Vec<Track>, soundcloud: Vec<Track>) -> Vec<Track> {
    let mut youtube = youtube;
    let mut extra = Vec::new();
    for cloud in soundcloud {
        match youtube.iter_mut().find(|tube| same_song(tube, &cloud)) {
            Some(tube) if !tube.playable => *tube = cloud,
            Some(_) => {}
            None => extra.push(cloud),
        }
    }
    let mut extra = extra.into_iter();
    let mut out = Vec::new();
    for (at, tube) in youtube.into_iter().enumerate() {
        out.push(tube);
        if at % 2 == 1 {
            out.extend(extra.next());
        }
    }
    out.extend(extra);
    out
}

/// The same recording: titles equal once case, punctuation and bracketed extras like
/// "(Official Video)" are gone, and a SoundCloud title may lead with "Artist - ". Artists
/// overlap one way or the other, and lengths are within 3 s.
fn same_song(tube: &Track, cloud: &Track) -> bool {
    if tube.duration.abs_diff(cloud.duration) > Duration::from_secs(3) {
        return false;
    }
    let artist = |track: &Track| {
        plain(
            track
                .artist_refs
                .first()
                .map_or(track.artists.as_str(), |artist| artist.name.as_str()),
        )
    };
    let (tube_artist, cloud_artist) = (artist(tube), artist(cloud));
    let tube_title = plain(&tube.name);
    let cloud_title = plain(&cloud.name);
    let cloud_title = cloud_title
        .strip_prefix(&tube_artist)
        .map(str::trim_start)
        .unwrap_or(&cloud_title);
    let artists_meet = !tube_artist.is_empty()
        && (cloud_artist.contains(&tube_artist)
            || (!cloud_artist.is_empty() && tube_artist.contains(&cloud_artist))
            || plain(&cloud.name).contains(&tube_artist));
    !tube_title.is_empty() && tube_title == cloud_title && artists_meet
}

/// Lowercase words without brackets and their contents, or punctuation.
fn plain(text: &str) -> String {
    let mut depth = 0u32;
    let mut out = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            ch if ch.is_alphanumeric() => out.push(ch),
            _ if !out.ends_with(' ') && !out.is_empty() => out.push(' '),
            _ => {}
        }
    }
    out.trim_end().to_owned()
}

#[cfg(test)]
mod blend_tests {
    use super::*;
    use crate::ArtistRef;

    fn song(id: &str, name: &str, artist: &str, secs: u64, playable: bool) -> Track {
        Track {
            id: Some(id.to_owned()),
            name: name.to_owned(),
            playable,
            artists: artist.to_owned(),
            artist_refs: vec![ArtistRef {
                name: artist.to_owned(),
                id: None,
            }],
            album: String::new(),
            album_id: None,
            cover: None,
            duration: Duration::from_secs(secs),
            added_at: None,
            added_by: None,
            playcount: None,
            popularity: 0,
            explicit: false,
            track_number: 0,
            disc_number: 0,
            tags: Vec::new(),
            languages: Vec::new(),
            credits: Vec::new(),
        }
    }

    #[test]
    fn set_links_retry_with_trailing_slug_words_dropped() {
        let url = Url::parse(
            "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de-los-ignorantes",
        )
        .unwrap();
        let shorter = shorten_set_slug(&url).unwrap();
        assert_eq!(
            shorter.as_str(),
            "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de-los"
        );
        let track = Url::parse("https://soundcloud.com/elantisocial/el-parking-de-ayer").unwrap();
        assert!(shorten_set_slug(&track).is_none());
    }

    #[test]
    fn duplicates_keep_youtube_unless_it_cannot_play() {
        let tube = vec![
            song("a", "Blue Sky", "Aoi", 200, true),
            song("b", "Night", "Kuro", 180, false),
            song("c", "Other", "X", 100, true),
        ];
        let cloud = vec![
            song(
                "soundcloud:1",
                "Aoi - Blue Sky (Official Audio)",
                "aoi_music",
                201,
                true,
            ),
            song("soundcloud:2", "Night", "Kuro Official", 182, true),
            song("soundcloud:3", "Something Else", "Y", 150, true),
            song("soundcloud:4", "Blue Sky", "Aoi", 260, true),
        ];
        let ids: Vec<_> = blend(tube, cloud)
            .into_iter()
            .map(|track| track.id.unwrap())
            .collect();
        assert_eq!(
            ids,
            ["a", "soundcloud:2", "soundcloud:3", "c", "soundcloud:4"]
        );
    }
}
