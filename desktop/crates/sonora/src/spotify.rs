use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail, ensure};
use music::{MusicApi, MusicProvider};
use reqwest::{Client, Url, redirect};

const MAX_PAGE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Track,
    Album,
    Playlist,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Metadata {
    pub kind: Kind,
    pub title: String,
    pub creator: Option<String>,
}

impl Metadata {
    pub fn query(&self) -> String {
        match &self.creator {
            Some(creator) => format!("{} {creator}", self.title),
            None => self.title.clone(),
        }
    }
}

fn is_spotify(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.host_str(), Some("open.spotify.com" | "spotify.link"))
}

fn item(url: &Url) -> Option<(Kind, &str)> {
    if url.host_str() != Some("open.spotify.com") {
        return None;
    }
    let mut parts = url.path_segments()?;
    let mut category = parts.next()?;
    if category.starts_with("intl-") {
        category = parts.next()?;
    }
    let id = parts.next()?;
    if !music::spotify::is_track_id(id) {
        return None;
    }
    if parts.any(|segment| !segment.is_empty()) {
        return None;
    }
    match category {
        "track" => Some((Kind::Track, id)),
        "album" => Some((Kind::Album, id)),
        "playlist" => Some((Kind::Playlist, id)),
        _ => None,
    }
}

pub fn supported_link(link: &str) -> Option<Url> {
    let url = if let Some(uri) = link.strip_prefix("spotify:") {
        let (kind, id) = uri.split_once(':')?;
        Url::parse(&format!("https://open.spotify.com/{kind}/{id}"))
    } else {
        Url::parse(link)
    };
    let mut url = url.ok()?;
    if !is_spotify(&url) || (url.host_str() == Some("open.spotify.com") && item(&url).is_none()) {
        return None;
    }
    if url.host_str() == Some("open.spotify.com") {
        url.set_query(None);
    }
    url.set_fragment(None);
    Some(url)
}

async fn fetch_page(url: Url) -> Result<reqwest::Response> {
    ensure!(is_spotify(&url), "unsupported Spotify link");
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 5 && is_spotify(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("unsupported Spotify redirect")
            }
        }))
        .build()?;
    Ok(client.get(url).send().await?.error_for_status()?)
}

async fn fetch(mut response: reqwest::Response) -> Result<Metadata> {
    let Some((kind, _)) = item(response.url()) else {
        bail!("unsupported Spotify content");
    };
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let remaining = MAX_PAGE_BYTES - bytes.len();
        bytes.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
        if bytes.len() == MAX_PAGE_BYTES || bytes.windows(7).any(|part| part == b"</head>") {
            break;
        }
    }
    extract(kind, &String::from_utf8_lossy(&bytes))
}

pub enum Match {
    Song(music::Track),
    Album(String),
    Playlist(String),
    Search(String),
}

pub async fn resolve(url: Url, spotify: Option<Arc<dyn MusicApi>>) -> Result<Match> {
    if let Some(spotify) = spotify {
        let url = if item(&url).is_some() {
            url
        } else {
            fetch_page(url).await?.url().clone()
        };
        let Some((kind, id)) = item(&url) else {
            bail!("unsupported Spotify content");
        };
        return match kind {
            Kind::Track => spotify.track(id).await.map(Match::Song),
            Kind::Album => Ok(Match::Album(id.to_owned())),
            Kind::Playlist => Ok(Match::Playlist(id.to_owned())),
        };
    }
    let metadata = fetch(fetch_page(url).await?).await?;
    let query = metadata.query();
    let youtube = music::youtube::YouTubeProvider::new()
        .restore()
        .await?
        .ok_or_else(|| anyhow::anyhow!("YouTube Music is unavailable"))?
        .api;
    let found = match metadata.kind {
        Kind::Track => youtube.search(&query).await.ok().and_then(|tracks| {
            tracks
                .into_iter()
                .find(|track| {
                    track.playable
                        && track.id.is_some()
                        && matches_credit(&metadata, &track.name, &track.artists)
                })
                .map(Match::Song)
        }),
        Kind::Album => youtube.search_albums(&query).await.ok().and_then(|albums| {
            albums
                .into_iter()
                .find(|album| matches_credit(&metadata, &album.name, &album.artists))
                .map(|album| Match::Album(album.id))
        }),
        Kind::Playlist => youtube
            .search_playlists(&query)
            .await
            .ok()
            .and_then(|playlists| {
                let title = normalized(&metadata.title);
                let mut matches = playlists
                    .into_iter()
                    .filter(|playlist| normalized(&playlist.name) == title);
                let first = matches.next()?;
                matches
                    .next()
                    .is_none()
                    .then_some(Match::Playlist(first.id))
            }),
    };
    Ok(found.unwrap_or(Match::Search(query)))
}

fn normalized(value: &str) -> String {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn matches_credit(metadata: &Metadata, title: &str, artists: &str) -> bool {
    normalized(&metadata.title) == normalized(title)
        && metadata.creator.as_deref().is_some_and(|creator| {
            let creator = normalized(creator);
            !creator.is_empty()
                && format!(" {} ", normalized(artists)).contains(&format!(" {creator} "))
        })
}

fn extract(kind: Kind, html: &str) -> Result<Metadata> {
    let property = |name: &str| meta(html, name);
    let mut title =
        property("og:title").ok_or_else(|| anyhow::anyhow!("Spotify title is unavailable"))?;
    if kind == Kind::Album
        && let Some(body) = title.strip_prefix("Listen to ")
        && let Some((name, _)) = body.rsplit_once(" - Album by ")
    {
        title = name.trim().to_owned();
    }
    ensure!(!title.is_empty(), "Spotify title is unavailable");
    let creator = match kind {
        Kind::Track | Kind::Album => property("og:description")
            .and_then(|value| {
                value
                    .split_once(" · ")
                    .map(|(name, _)| name.trim().to_owned())
            })
            .filter(|name| !name.is_empty()),
        Kind::Playlist => None,
    };
    Ok(Metadata {
        kind,
        title,
        creator,
    })
}

/// The `content` of `<meta property="{name}">`. Spotify's server HTML puts one tag per
/// property with double-quoted attributes, so a scan is enough.
fn meta(html: &str, name: &str) -> Option<String> {
    let needle = format!("property=\"{name}\"");
    html.split("<meta").skip(1).find_map(|tag| {
        let tag = &tag[..tag.find('>')?];
        if !tag.contains(&needle) {
            return None;
        }
        let (_, rest) = tag.split_once("content=\"")?;
        let value = unescape(rest.split('"').next()?);
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|end| *end <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_direct_and_shared_spotify_links() {
        let direct = "https://open.spotify.com/intl-es/track/6rqhFgbbKwnb9MLmUQDhG6?si=tracking";
        let url = supported_link(direct).unwrap();
        assert_eq!(item(&url), Some((Kind::Track, "6rqhFgbbKwnb9MLmUQDhG6")));
        assert_eq!(
            supported_link("spotify:track:6rqhFgbbKwnb9MLmUQDhG6")
                .as_ref()
                .and_then(item),
            item(&url)
        );
        assert!(url.query().is_none());
        assert!(supported_link("https://spotify.link/share").is_some());
        assert!(
            supported_link("https://open.spotify.com@other.test/track/6rqhFgbbKwnb9MLmUQDhG6")
                .is_none()
        );
        assert!(
            supported_link("https://open.spotify.com:8443/track/6rqhFgbbKwnb9MLmUQDhG6").is_none()
        );
    }

    #[test]
    fn requires_the_title_and_artist_for_song_matches() {
        let song = Metadata {
            kind: Kind::Track,
            title: "Pulse!".into(),
            creator: Some("Example Artist".into()),
        };
        assert!(matches_credit(&song, "Pulse", "Example Artist & Guest"));
        assert!(!matches_credit(&song, "Pulse", "Other Artist"));
        assert!(!matches_credit(&song, "Pulse (Live)", "Example Artist"));
    }

    #[test]
    fn decodes_public_metadata() {
        let html = r#"<meta property="og:title" content="Listen to A &amp; B - Album by An Artist | Spotify">
            <meta property="og:description" content="An Artist · album · 2026">"#;
        let metadata = extract(Kind::Album, html).unwrap();
        assert_eq!(metadata.title, "A & B");
        assert_eq!(metadata.query(), "A & B An Artist");
        assert!(extract(Kind::Track, "").is_err());
        assert_eq!(
            unescape("Caf&#233; &#x2665; &bogus; & x"),
            "Café ♥ &bogus; & x"
        );
    }
}
