// SPDX-License-Identifier: GPL-3.0-only

//! Signed-out SoundCloud search and audio using the public web client.

mod audio;
mod http;
mod wire;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use tokio::sync::Semaphore;

use crate::Track;
use crate::downloads::Download;

use self::http::{Host, Http};
use self::wire::{PREFIX, PublicTrack, Search, track_number};

const SEARCH_LIMIT: usize = 25;
const SHARE_CACHE_LIMIT: usize = 256;

pub fn is_public_link(url: &str) -> bool {
    http::is_public_link(url)
}

pub fn is_track_id(id: &str) -> bool {
    id.starts_with(PREFIX)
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

    pub async fn resolve(&self, link: &str) -> Result<Track> {
        tokio::time::timeout(Duration::from_secs(40), async {
            let url = self.http.canonical_link(link).await?;
            let raw: PublicTrack = self.http.api("resolve", &[("url", url.as_str())]).await?;
            self.map_track(&raw)
                .context("SoundCloud link does not lead to a full public track")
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
        self.fetch_download(id).await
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
        if let Some(id) = &track.id
            && let Some(url) = raw.permalink_url.as_deref()
            && let Ok(mut url) = Host::Link.parse(url)
            && let Ok(mut shares) = self.shares.lock()
        {
            url.set_query(None);
            url.set_fragment(None);
            shares.retain(|(known, _)| known != id);
            shares.push_front((id.clone(), url.into()));
            shares.truncate(SHARE_CACHE_LIMIT);
        }
        Some(track)
    }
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
    fn duplicates_keep_youtube_unless_it_cannot_play() {
        let tube = vec![
            song("a", "Blue Sky", "Aoi", 200, true),
            song("b", "Night", "Kuro", 180, false),
            song("c", "Other", "X", 100, true),
        ];
        let cloud = vec![
            song("soundcloud:1", "Aoi - Blue Sky (Official Audio)", "aoi_music", 201, true),
            song("soundcloud:2", "Night", "Kuro Official", 182, true),
            song("soundcloud:3", "Something Else", "Y", 150, true),
            song("soundcloud:4", "Blue Sky", "Aoi", 260, true),
        ];
        let ids: Vec<_> = blend(tube, cloud)
            .into_iter()
            .map(|track| track.id.unwrap())
            .collect();
        assert_eq!(ids, ["a", "soundcloud:2", "soundcloud:3", "c", "soundcloud:4"]);
    }
}
