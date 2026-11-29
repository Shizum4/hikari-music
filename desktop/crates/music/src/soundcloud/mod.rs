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
