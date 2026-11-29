// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use anyhow::{Result, bail, ensure};
use reqwest::Url;
use serde::Deserialize;

use super::http::Host;
use crate::{ArtistRef, Track};

pub(super) const PREFIX: &str = "soundcloud:";
const DURATION_TOLERANCE: u64 = 2_000;

#[derive(Deserialize)]
pub(super) struct Search {
    pub collection: Vec<PublicTrack>,
}

#[derive(Deserialize)]
pub(super) struct PublicTrack {
    pub id: Option<u64>,
    kind: Option<String>,
    title: Option<String>,
    policy: Option<String>,
    sharing: Option<String>,
    streamable: Option<bool>,
    duration: Option<u64>,
    full_duration: Option<u64>,
    user: Option<User>,
    artwork_url: Option<String>,
    pub permalink_url: Option<String>,
    pub track_authorization: Option<String>,
    media: Option<Media>,
}

#[derive(Deserialize)]
struct User {
    username: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct Media {
    transcodings: Vec<Transcoding>,
}

#[derive(Deserialize)]
struct Transcoding {
    url: String,
    preset: Option<String>,
    snipped: Option<bool>,
    duration: Option<u64>,
    format: Format,
}

#[derive(Deserialize)]
struct Format {
    protocol: String,
    mime_type: String,
}

pub(super) struct AudioFormat {
    pub url: Url,
    pub extension: &'static str,
    pub hls: bool,
    quality: u32,
}

impl PublicTrack {
    fn full_duration_ms(&self) -> Option<u64> {
        if self.kind.as_deref() != Some("track")
            || self.sharing.as_deref() != Some("public")
            || self.streamable != Some(true)
            || !matches!(self.policy.as_deref(), Some("ALLOW" | "MONETIZE"))
        {
            return None;
        }
        let duration = self.duration?;
        let full = self.full_duration.unwrap_or(duration);
        (duration > 0
            && self
                .full_duration
                .is_none_or(|_| duration.abs_diff(full) <= DURATION_TOLERANCE))
        .then_some(full)
    }

    pub(super) fn formats(&self) -> Vec<AudioFormat> {
        let Some(duration) = self.full_duration_ms() else {
            return Vec::new();
        };
        let Some(media) = &self.media else {
            return Vec::new();
        };
        let mut formats: Vec<_> = media
            .transcodings
            .iter()
            .filter_map(|item| {
                if item.snipped != Some(false)
                    || item
                        .duration
                        .is_some_and(|actual| actual.abs_diff(duration) > DURATION_TOLERANCE)
                {
                    return None;
                }
                let url = Host::Api.parse(&item.url).ok()?;
                if url.query().is_some()
                    || url.fragment().is_some()
                    || !url.path().starts_with("/media/")
                    || url.path().to_ascii_lowercase().contains("preview")
                {
                    return None;
                }
                let mime = item.format.mime_type.split(';').next()?.trim();
                let (extension, hls, quality) = match (item.format.protocol.as_str(), mime) {
                    ("progressive", "audio/mpeg") if url.path().ends_with("/progressive") => {
                        ("mp3", false, 128)
                    }
                    ("progressive", "audio/mp4") if url.path().ends_with("/progressive") => {
                        ("m4a", false, aac_rate(item.preset.as_deref()))
                    }
                    ("hls", "audio/mp4") if url.path().ends_with("/hls") => {
                        ("m4a", true, aac_rate(item.preset.as_deref()))
                    }
                    _ => return None,
                };
                Some(AudioFormat {
                    url,
                    extension,
                    hls,
                    quality,
                })
            })
            .collect();
        formats.sort_by_key(|format| (std::cmp::Reverse(format.quality), format.hls));
        formats
    }

    pub(super) fn track(&self) -> Option<Track> {
        let id = self.id.filter(|id| *id > 0)?;
        let duration = Duration::from_millis(self.full_duration_ms()?);
        if self.formats().is_empty() {
            return None;
        }
        let name = self.title.as_ref()?.clone();
        let artists = self
            .user
            .as_ref()
            .and_then(|user| user.username.clone())
            .unwrap_or_default();
        let cover = self
            .artwork_url
            .as_deref()
            .and_then(artwork)
            .or_else(|| self.user.as_ref()?.avatar_url.as_deref().and_then(artwork));
        Some(Track {
            id: Some(format!("{PREFIX}{id}")),
            name,
            playable: true,
            artist_refs: vec![ArtistRef {
                name: artists.clone(),
                id: None,
            }],
            artists,
            album: String::new(),
            album_id: None,
            cover,
            duration,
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
        })
    }
}

fn aac_rate(preset: Option<&str>) -> u32 {
    match preset {
        Some("aac_160k") => 160,
        Some("aac_256k") => 256,
        _ => 96,
    }
}

fn artwork(input: &str) -> Option<String> {
    let url = Host::Art.parse(input).ok()?;
    Some(url.to_string())
}

pub(super) fn track_number(id: &str) -> Result<u64> {
    let Some(id) = id.strip_prefix(PREFIX) else {
        bail!("invalid SoundCloud track ID");
    };
    ensure!(
        !id.is_empty() && id.len() <= 20 && id.bytes().all(|byte| byte.is_ascii_digit()),
        "invalid SoundCloud track ID"
    );
    let id = id.parse()?;
    ensure!(id > 0, "invalid SoundCloud track ID");
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> serde_json::Value {
        json!({
            "id": 123, "kind": "track", "title": "Song", "sharing": "public", "policy": "ALLOW",
            "streamable": true, "duration": 120_000, "full_duration": 120_010,
            "media": { "transcodings": [{
                "url": "https://api-v2.soundcloud.com/media/example/stream/progressive",
                "format": { "protocol": "progressive", "mime_type": "audio/mpeg" },
                "duration": 120_000, "snipped": false
            }] }
        })
    }

    #[test]
    fn requires_a_supported_full_public_stream() {
        let parse = |value| {
            serde_json::from_value::<PublicTrack>(value)
                .unwrap()
                .track()
        };
        assert_eq!(
            parse(fixture()).unwrap().id.as_deref(),
            Some("soundcloud:123")
        );
        let mut value = fixture();
        value["policy"] = json!("SNIP");
        assert!(parse(value).is_none());

        let mut value = fixture();
        value["sharing"] = json!("private");
        assert!(parse(value).is_none());

        let mut value = fixture();
        value["duration"] = json!(30_000);
        assert!(parse(value).is_none());

        let mut value = fixture();
        value["media"]["transcodings"][0]["snipped"] = json!(true);
        assert!(parse(value).is_none());

        let mut value = fixture();
        value["media"]["transcodings"][0]["duration"] = json!(30_000);
        assert!(parse(value).is_none());
    }
}
