// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use anyhow::{Result, bail, ensure};
use reqwest::Url;
use serde::Deserialize;

use super::http::Host;
use crate::{Album, ArtistRef, ReleaseType, Track};

pub(super) const ALBUM_PREFIX: &str = "soundcloud:album:";
pub(super) const USER_PREFIX: &str = "soundcloud:user:";
pub(super) const PREFIX: &str = "soundcloud:";
const DURATION_TOLERANCE: u64 = 2_000;

#[derive(Deserialize)]
pub(super) struct Search {
    pub collection: Vec<PublicTrack>,
}

#[derive(Deserialize)]
pub(super) struct AlbumSearch {
    pub collection: Vec<PublicAlbum>,
}

#[derive(Deserialize)]
pub(super) struct UserSearch {
    pub collection: Vec<User>,
}

#[derive(Deserialize)]
pub(super) struct PublicAlbum {
    pub id: u64,
    title: Option<String>,
    artwork_url: Option<String>,
    release_date: Option<String>,
    set_type: Option<String>,
    published_at: Option<String>,
    track_count: Option<u32>,
    pub permalink_url: Option<String>,
    /// The resolvable slug; `permalink_url` can carry extra title words that the API cannot resolve.
    permalink: Option<String>,
    user: Option<User>,
    #[serde(default)]
    pub tracks: Vec<PublicTrack>,
}

impl PublicAlbum {
    /// The set link the provider's resolve endpoint accepts; `permalink_url` can 404 on it.
    pub fn share_url(&self) -> Option<String> {
        let owner = self.user.as_ref()?.permalink_url.as_deref()?;
        let slug = self.permalink.as_deref()?;
        Some(format!("{}/sets/{slug}", owner.trim_end_matches('/')))
    }

    pub fn map(&self) -> Option<Album> {
        let cover = self
            .artwork_url
            .as_deref()
            .and_then(artwork)
            .or_else(|| {
                self.tracks
                    .iter()
                    .find_map(|track| track.artwork_url.as_deref().and_then(artwork))
            })
            .or_else(|| self.user.as_ref()?.avatar_url.as_deref().and_then(artwork));
        let artists = self
            .user
            .as_ref()
            .and_then(|user| user.username.clone())
            .unwrap_or_default();
        let release_date = self
            .release_date
            .clone()
            .or_else(|| self.published_at.clone())
            .unwrap_or_default();
        let year = release_date
            .get(..4)
            .and_then(|year| year.parse().ok())
            .unwrap_or_default();
        Some(Album {
            id: format!("{ALBUM_PREFIX}{}", self.id),
            name: self.title.clone()?,
            artist_refs: vec![ArtistRef {
                name: artists.clone(),
                id: self.user.as_ref().and_then(User::local_id),
            }],
            artists,
            cover_large: cover.clone(),
            cover,
            release_type: match self.set_type.as_deref() {
                Some("ep") => ReleaseType::Ep,
                Some("single") => ReleaseType::Single,
                Some("compilation") => ReleaseType::Compilation,
                _ => ReleaseType::Album,
            },
            year,
            track_count: self.track_count.unwrap_or_default(),
            release_date,
            label: String::new(),
            copyrights: Vec::new(),
            added_at: None,
        })
    }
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
    /// What the label or artist filled in: the real artist and album, where the uploader is
    /// often a channel name.
    publisher_metadata: Option<Publisher>,
    artwork_url: Option<String>,
    pub permalink_url: Option<String>,
    pub track_authorization: Option<String>,
    media: Option<Media>,
}

#[derive(Deserialize)]
pub(super) struct User {
    pub id: Option<u64>,
    pub username: Option<String>,
    pub description: Option<String>,
    pub permalink_url: Option<String>,
    avatar_url: Option<String>,
}

impl User {
    pub fn local_id(&self) -> Option<String> {
        Some(format!("{USER_PREFIX}{}", self.id?))
    }

    pub fn cover(&self) -> Option<String> {
        self.avatar_url.as_deref().and_then(artwork)
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum Resolved {
    Track(PublicTrack),
    Playlist(PublicAlbum),
    User(User),
}

#[derive(Deserialize)]
struct Publisher {
    artist: Option<String>,
    album_title: Option<String>,
    release_title: Option<String>,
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
        let publisher = self.publisher_metadata.as_ref();
        let filled = |value: Option<&String>| {
            value
                .map(|text| text.trim())
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let artists = filled(publisher.and_then(|meta| meta.artist.as_ref()))
            .or_else(|| self.user.as_ref().and_then(|user| user.username.clone()))
            .unwrap_or_default();
        let album = filled(publisher.and_then(|meta| meta.album_title.as_ref()))
            .or_else(|| filled(publisher.and_then(|meta| meta.release_title.as_ref())))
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
                id: self.user.as_ref().and_then(User::local_id),
            }],
            artists,
            album,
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
    fn publisher_artist_and_album_beat_the_uploader() {
        let mut value = fixture();
        value["user"] = json!({"username": "LabelChannel"});
        value["publisher_metadata"] = json!({"artist": "Real Artist", "album_title": "The Album"});
        let track = serde_json::from_value::<PublicTrack>(value)
            .unwrap()
            .track()
            .unwrap();
        assert_eq!(track.artists, "Real Artist");
        assert_eq!(track.album, "The Album");
        let mut bare = fixture();
        bare["user"] = json!({"username": "Uploader"});
        let track = serde_json::from_value::<PublicTrack>(bare)
            .unwrap()
            .track()
            .unwrap();
        assert_eq!(
            (track.artists.as_str(), track.album.as_str()),
            ("Uploader", "")
        );
    }

    #[test]
    fn set_share_url_ignores_the_expanded_permalink() {
        let album: PublicAlbum = serde_json::from_value(json!({
            "id": 1,
            "title": "Set",
            "permalink": "bienvenidos-al-mundo-de-los",
            "permalink_url": "https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de-los-ignorantes",
            "user": {"id": 2, "permalink_url": "https://soundcloud.com/user-262155908"}
        }))
        .unwrap();
        assert_eq!(
            album.share_url().as_deref(),
            Some("https://soundcloud.com/user-262155908/sets/bienvenidos-al-mundo-de-los")
        );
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
