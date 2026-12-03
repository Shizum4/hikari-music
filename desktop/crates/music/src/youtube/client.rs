use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use async_trait::async_trait;
use tokio::task::JoinSet;
use ytmusic::YtMusic;

use crate::soundcloud::{SoundCloudClient, artist_name_key, is_album_id, is_artist_id, is_track_id};
use crate::youtube::{genres, radio, subscriptions, wire};
use crate::{
    Album, AlbumCatalogue, AlbumDetail, Artist, ArtistCatalogue, ArtistProfile, Feed, Genre,
    GenreDetail, HomeFeed, MediaKind, MusicApi, Playlist, PlaylistDetail, SUGGESTIONS, SavedArtist,
    Track, UserProfile, escape,
};

const PORTRAIT_LIMIT: usize = 24;
const EPISODES: &str = "SE";

pub struct YouTubeClient {
    api: Arc<YtMusic>,
    /// What downloads go through: the account's client in Downloads mode, else `api`.
    stream: Arc<YtMusic>,
    account: String,
    soundcloud: Option<Arc<SoundCloudClient>>,
}

impl YouTubeClient {
    pub fn new(api: Arc<YtMusic>) -> Self {
        Self {
            stream: api.clone(),
            api,
            account: String::new(),
            soundcloud: None,
        }
    }

    pub(super) fn streaming_with(mut self, stream: Arc<YtMusic>) -> Self {
        self.stream = stream;
        self
    }

    pub(super) fn with_soundcloud(mut self, client: Arc<SoundCloudClient>) -> Self {
        self.soundcloud = Some(client);
        self
    }

    async fn search_youtube(&self, query: &str) -> Result<Vec<Track>> {
        Ok(self
            .api
            .search_songs(query)
            .await?
            .into_iter()
            .enumerate()
            .map(|(index, track)| wire::track(track, index as u32))
            .collect())
    }

    pub fn owned_by(mut self, account: impl Into<String>) -> Self {
        self.account = account.into();
        self
    }

    async fn youtube_artist(&self, id: &str) -> Result<Artist> {
        let mut artist = self.api.artist(id).await?;
        self.hydrate_durations(&mut artist.top_tracks).await;
        Ok(wire::artist(artist))
    }

    async fn matching_youtube_artist(&self, name: &str) -> Option<String> {
        let (songs, albums) = tokio::join!(self.api.search_songs(name), self.api.search_albums(name));
        let matching = artist_name_key(name);
        let mut ids: Vec<String> = songs.unwrap_or_default().into_iter().flat_map(|song| song.artists)
            .chain(albums.unwrap_or_default().into_iter().flat_map(|album| album.artists))
            .filter(|artist| artist_name_key(&artist.name) == matching)
            .filter_map(|artist| artist.id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() == 1 { ids.pop() } else { None }
    }

    async fn hydrate_durations(&self, tracks: &mut [ytmusic::Track]) {
        let mut tasks = JoinSet::new();
        for (index, track) in tracks.iter().enumerate() {
            if track.duration.is_some() {
                continue;
            }
            let Some(video_id) = track.video_id.clone() else {
                continue;
            };
            let api = self.api.clone();
            tasks.spawn(async move { (index, api.track_duration(&video_id).await) });
        }
        while let Some(result) = tasks.join_next().await {
            if let Ok((index, Some(duration))) = result {
                tracks[index].duration = Some(duration);
            }
        }
    }
}

impl YouTubeClient {
    /// The guest (visionOS) player's highest-bitrate Opus stream with a direct url, if any.
    /// `ytmusic::YtMusic::load_audio` always prefers AAC, so downloads ask for Opus here.
    async fn best_opus(&self, track_id: &str) -> Result<Option<ytmusic::AudioFormat>> {
        let client = ytmusic::Client::VisionOs;
        let response = self.stream.player_response(track_id, client).await?;
        let formats = response
            .pointer("/streamingData/adaptiveFormats")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let best = formats
            .iter()
            .filter(|format| {
                format
                    .get("mimeType")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|mime| mime.starts_with("audio/webm") && mime.contains("opus"))
            })
            .filter_map(|format| {
                let number = |key: &str| {
                    format
                        .get(key)
                        .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()))
                };
                Some(ytmusic::AudioFormat {
                    itag: number("itag")? as u32,
                    url: format.get("url")?.as_str()?.to_owned(),
                    mime: format.get("mimeType")?.as_str()?.to_owned(),
                    codec: "opus".to_owned(),
                    bitrate: number("bitrate").unwrap_or(0) as u32,
                    duration: None,
                    content_length: number("contentLength"),
                    loudness_db: None,
                    user_agent: client.user_agent(),
                })
            })
            .max_by_key(|format| format.bitrate);
        Ok(best)
    }
}

#[async_trait]
impl MusicApi for YouTubeClient {
    fn share_url(&self, kind: MediaKind, id: &str) -> Option<String> {
        if is_track_id(id) || is_album_id(id) || is_artist_id(id) {
            return self.soundcloud.as_ref()?.share_url(id);
        }
        let id = escape::component(id);
        let url = match kind {
            MediaKind::Track => format!("https://music.youtube.com/watch?v={id}"),
            MediaKind::Album => format!("https://music.youtube.com/browse/{id}"),
            MediaKind::Artist => format!("https://music.youtube.com/channel/{id}"),
            MediaKind::Playlist => format!("https://music.youtube.com/playlist?list={id}"),
        };
        Some(url)
    }

    async fn music_video(&self, track: &Track) -> Result<Option<String>> {
        let Some(id) = track
            .id
            .as_deref()
            .filter(|id| id.len() == 11 && !track.duration.is_zero())
        else {
            return Ok(None);
        };
        let response = self.api.execute(
            "search",
            ytmusic::Client::Music,
            serde_json::json!({ "query": format!("{} {}", track.name, track.artists), "params": "EgWKAQIQAWoKEAkQBRAKEAMQBA%3D%3D" }),
        ).await?;
        let candidates = ytmusic::parse::find_renderers(&response, "musicShelfRenderer")
            .into_iter()
            .flat_map(|shelf| {
                shelf
                    .get("contents")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
            })
            .filter_map(ytmusic::parse::list_item_track)
            .filter(|candidate| candidate.available && candidate.is_video());
        let match_id = candidates
            .filter(|video| {
                video.video_id.as_deref() == Some(id)
                    || (video.title.eq_ignore_ascii_case(&track.name)
                        && video.artists.iter().any(|artist| {
                            track
                                .artist_refs
                                .iter()
                                .any(|known| known.name.eq_ignore_ascii_case(&artist.name))
                        })
                        && video.duration.is_some_and(|duration| {
                            duration.abs_diff(track.duration).as_secs_f64() < 2.
                        }))
            })
            .find_map(|video| video.video_id);
        let Some(video) = match_id else {
            return Ok(None);
        };
        let response = self
            .stream
            .player_response(&video, ytmusic::Client::VisionOs)
            .await?;
        let format = response
            .pointer("/streamingData/adaptiveFormats")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|format| {
                let height = format.get("height")?.as_u64()?;
                let mime = format.get("mimeType")?.as_str()?;
                let url = reqwest::Url::parse(format.get("url")?.as_str()?).ok()?;
                (height <= 480
                    && mime.starts_with("video/mp4")
                    && url.scheme() == "https"
                    && url
                        .host_str()
                        .is_some_and(|host| host.ends_with(".googlevideo.com"))
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.port().is_none())
                .then_some((height, url.to_string()))
            })
            .max_by_key(|(height, _)| *height);
        Ok(format.map(|(_, url)| url))
    }

    async fn resolve_share_url(&self, kind: MediaKind, id: &str) -> Option<String> {
        if is_track_id(id) || is_album_id(id) || is_artist_id(id) {
            return self.soundcloud.as_ref()?.resolve_share_url(id).await;
        }
        self.share_url(kind, id)
    }

    async fn profile(&self) -> Result<UserProfile> {
        Ok(wire::profile(self.api.profile().await?))
    }

    async fn artist(&self, artist_id: &str) -> Result<Artist> {
        if is_artist_id(artist_id) {
            let source = self.soundcloud.as_ref().context("SoundCloud is unavailable")?;
            let mut artist = source.artist(artist_id).await?;
            if let Some(id) = self.matching_youtube_artist(&artist.name).await {
                let (youtube, discography) = tokio::join!(self.youtube_artist(&id), self.api.discography(&id));
                if let Ok(youtube) = youtube {
                    artist.top_tracks = crate::soundcloud::blend(youtube.top_tracks, artist.top_tracks);
                    if let Ok(discography) = discography {
                        artist.albums.extend(discography.into_iter().map(wire::album));
                    } else {
                        artist.albums.extend(youtube.albums);
                    }
                }
            }
            return Ok(artist);
        }
        let mut artist = self.youtube_artist(artist_id).await?;
        if let Some(source) = &self.soundcloud {
            let key = artist_name_key(&artist.name);
            let matching = source.search_artists(&artist.name).await.unwrap_or_default().into_iter()
                .filter(|candidate| artist_name_key(&candidate.name) == key).collect::<Vec<_>>();
            if let [candidate] = matching.as_slice()
                && let Ok(soundcloud) = source.artist(&candidate.id).await
            {
                artist.top_tracks = crate::soundcloud::blend(artist.top_tracks, soundcloud.top_tracks);
                artist.albums.extend(soundcloud.albums);
            }
        }
        Ok(artist)
    }

    async fn artist_catalogue(&self, artist_id: &str, _known: &[Track]) -> Result<ArtistCatalogue> {
        if is_artist_id(artist_id) {
            return Ok(ArtistCatalogue::default());
        }
        let albums = self
            .api
            .discography(artist_id)
            .await?
            .into_iter()
            .map(wire::album)
            .collect();
        Ok(ArtistCatalogue {
            albums,
            ..ArtistCatalogue::default()
        })
    }

    async fn artist_profile(&self, artist_id: &str) -> Result<ArtistProfile> {
        if is_artist_id(artist_id) {
            let source = self
                .soundcloud
                .as_ref()
                .context("SoundCloud is unavailable")?;
            return source.artist_profile(artist_id).await;
        }
        Ok(wire::artist_profile(&self.api.artist(artist_id).await?))
    }

    async fn artist_images(&self, ids: Vec<String>) -> Result<HashMap<String, String>> {
        let mut tasks = JoinSet::new();
        for id in ids
            .into_iter()
            .filter(|id| !is_artist_id(id))
            .take(PORTRAIT_LIMIT)
        {
            let api = self.api.clone();
            tasks.spawn(async move {
                let artist = api.artist(&id).await.ok()?;
                let image = wire::cover_large(&artist.thumbnails)?;
                Some((id, image))
            });
        }
        let mut images = HashMap::new();
        while let Some(result) = tasks.join_next().await {
            if let Ok(Some((id, image))) = result {
                images.insert(id, image);
            }
        }
        Ok(images)
    }

    async fn saved_tracks(&self) -> Result<Vec<Track>> {
        Ok(self
            .api
            .liked_songs_resolved()
            .await?
            .into_iter()
            .enumerate()
            .map(|(index, track)| wire::track(track, index as u32))
            .collect())
    }

    async fn set_track_saved(&self, track_id: &str, saved: bool) -> Result<()> {
        anyhow::ensure!(
            !is_track_id(track_id),
            "SoundCloud likes belong to the local library"
        );
        self.api.rate_track(track_id, saved).await
    }

    /// Downloads the best original stream: the guest player's highest-bitrate Opus when it
    /// serves one (stored as Ogg Opus after a remux), else what the player would play, which
    /// is AAC.
    async fn download(&self, track_id: &str) -> Result<crate::downloads::Download> {
        self.download_with_progress(track_id, &|_, _| {}).await
    }

    async fn download_with_progress(
        &self,
        track_id: &str,
        progress: &crate::downloads::Progress<'_>,
    ) -> Result<crate::downloads::Download> {
        if is_track_id(track_id) {
            return self
                .soundcloud
                .as_ref()
                .context("SoundCloud is unavailable")?
                .download_with_progress(track_id, progress)
                .await;
        }
        match self.best_opus(track_id).await {
            Ok(Some(format)) => match self.stream.download(&format).await {
                Ok(bytes) => {
                    progress(bytes.len() as u64, Some(bytes.len() as u64));
                    return Ok(crate::downloads::Download {
                        bytes,
                        extension: "webm",
                    });
                }
                Err(error) => log::debug!("youtube: opus stream refused, falling back: {error:#}"),
            },
            Ok(None) => {}
            Err(error) => log::debug!("youtube: no opus stream for {track_id}: {error:#}"),
        }
        let (format, mut body) = self.stream.open_audio(track_id).await?;
        let total = body.total();
        let mut bytes = Vec::new();
        while let Some(chunk) = body.chunk().await? {
            bytes.extend_from_slice(&chunk);
            progress(bytes.len() as u64, total);
        }
        let extension = match format.mime.split(';').next().unwrap_or_default() {
            "audio/mp4" => "m4a",
            "audio/webm" => "webm",
            mime => anyhow::bail!("youtube serves no downloadable audio container: {mime}"),
        };
        Ok(crate::downloads::Download { bytes, extension })
    }

    async fn track(&self, track_id: &str) -> Result<Track> {
        if is_track_id(track_id) {
            return self
                .soundcloud
                .as_ref()
                .context("SoundCloud is unavailable")?
                .track(track_id)
                .await;
        }
        let response = self
            .api
            .player_response(track_id, ytmusic::Client::Music)
            .await?;
        let details = response
            .get("videoDetails")
            .context("player response has no video details")?;
        let title = details
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let author = details
            .get("author")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let seconds: u64 = details
            .get("lengthSeconds")
            .and_then(serde_json::Value::as_str)
            .and_then(|length| length.parse().ok())
            .unwrap_or(0);
        let channel = details
            .get("channelId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let source = ytmusic::Track {
            video_id: Some(track_id.to_string()),
            title,
            artists: vec![ytmusic::ArtistRef {
                name: author,
                id: channel,
            }],
            album: None,
            duration: Some(std::time::Duration::from_secs(seconds)),
            thumbnails: Vec::new(),
            explicit: false,
            available: true,
            kind: ytmusic::TrackKind::Song,
            set_video_id: None,
            liked: None,
            views: None,
        };
        let mut track = wire::track(source, 0);
        track.cover = details
            .get("thumbnail")
            .map(|thumbnail| {
                let thumbs = collect_thumbnails(thumbnail);
                wire::cover(&thumbs)
            })
            .unwrap_or_default();
        Ok(track)
    }

    async fn track_playcount(&self, _track_id: &str) -> Result<Option<u64>> {
        Ok(None)
    }

    async fn playlists(&self) -> Result<Vec<Playlist>> {
        Ok(self
            .api
            .library_playlists()
            .await?
            .into_iter()
            .filter_map(|playlist| library_playlist(playlist, &self.account))
            .collect())
    }

    async fn create_playlist(&self, name: &str) -> Result<String> {
        self.api.create_playlist(name).await
    }

    async fn rename_playlist(&self, playlist_id: &str, name: &str) -> Result<()> {
        self.api.rename_playlist(playlist_id, name).await
    }

    async fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        self.api.delete_playlist(playlist_id).await
    }

    async fn remove_playlist_from_library(&self, playlist_id: &str) -> Result<()> {
        self.api.rate_playlist(playlist_id, false).await
    }

    async fn add_playlist_to_library(&self, playlist_id: &str) -> Result<()> {
        self.api.rate_playlist(playlist_id, true).await
    }

    async fn set_playlist_public(&self, playlist_id: &str, public: bool) -> Result<()> {
        self.api.set_playlist_privacy(playlist_id, public).await
    }

    async fn add_track_to_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()> {
        self.api.add_playlist_track(playlist_id, track_id).await
    }

    async fn remove_track_from_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()> {
        let tracks = self.api.playlist(playlist_id).await?.tracks;
        let seat = |list: &[ytmusic::Track]| {
            list.iter()
                .position(|track| track.video_id.as_deref() == Some(track_id))
        };
        let index = match seat(&tracks) {
            Some(index) => index,
            None => seat(&self.api.swap_playable(tracks.clone()).await)
                .context("track is not in the playlist")?,
        };
        let track = tracks.get(index).context("track is not in the playlist")?;
        let video_id = track.video_id.as_deref().context("track has no video id")?;
        let set_video_id = track
            .set_video_id
            .as_deref()
            .context("track cannot be removed from this playlist")?;
        self.api
            .remove_playlist_track(playlist_id, video_id, set_video_id)
            .await
    }

    async fn saved_albums(&self) -> Result<Vec<Album>> {
        Ok(self
            .api
            .library_albums()
            .await?
            .into_iter()
            .map(wire::album)
            .collect())
    }

    async fn set_album_saved(&self, album_id: &str, saved: bool) -> Result<()> {
        let detail = self.api.album(album_id).await?;
        let playlist_id = detail
            .album
            .playlist_id
            .context("album has no audio playlist")?;
        self.api
            .rate_playlist(&playlist_id, saved)
            .await
            .with_context(|| format!("cannot rate the album {album_id} as {playlist_id}"))
    }

    async fn saved_artists(&self) -> Result<Vec<SavedArtist>> {
        subscriptions::saved(&self.api).await
    }

    async fn set_artist_saved(&self, artist_id: &str, saved: bool) -> Result<()> {
        subscriptions::set_saved(&self.api, artist_id, saved).await
    }

    async fn album(&self, album_id: &str) -> Result<AlbumDetail> {
        if is_album_id(album_id) {
            return self
                .soundcloud
                .as_ref()
                .context("SoundCloud is unavailable")?
                .album(album_id)
                .await;
        }
        let mut detail = self.api.album(album_id).await?;
        detail.tracks = self.api.swap_playable(detail.tracks).await;
        Ok(wire::album_detail(detail))
    }

    async fn album_tracks(&self, album_id: &str) -> Result<Vec<Track>> {
        Ok(self.album(album_id).await?.tracks)
    }

    /// The artist's own releases without the album the page is already showing. Similar
    /// artists stay out: the client library reads no similarity off artist pages.
    async fn album_catalogue(
        &self,
        album_id: &str,
        artist_id: Option<&str>,
    ) -> Result<AlbumCatalogue> {
        let Some(artist_id) = artist_id else {
            return Ok(AlbumCatalogue::default());
        };
        let artist = self
            .api
            .artist(artist_id)
            .await
            .with_context(|| format!("cannot load more from artist {artist_id}"))?;
        let also_like = artist
            .albums
            .into_iter()
            .chain(artist.singles)
            .map(wire::album)
            .filter(|album| album.id != album_id)
            .take(SUGGESTIONS)
            .collect();
        Ok(AlbumCatalogue {
            also_like,
            similar: Vec::new(),
        })
    }

    async fn playlist(&self, playlist_id: &str) -> Result<PlaylistDetail> {
        let mut detail = self.api.playlist_page(playlist_id).await?;
        detail.tracks = self.api.swap_playable(detail.tracks).await;
        Ok(wire::playlist_detail(detail))
    }

    async fn playlist_continuation(
        &self,
        continuation: &str,
    ) -> Result<(Vec<Track>, Option<String>)> {
        let mut page = self.api.playlist_continuation(continuation).await?;
        page.tracks = self.api.swap_playable(page.tracks).await;
        Ok(wire::playlist_page(page))
    }

    async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<Track>> {
        let mut detail = self.api.playlist(playlist_id).await?;
        detail.tracks = self.api.swap_playable(detail.tracks).await;
        Ok(wire::playlist_detail(detail).tracks)
    }

    async fn playlist_covers(&self, playlist_id: &str, wanted: usize) -> Result<Vec<String>> {
        let mut tracks = self.api.playlist_page(playlist_id).await?.tracks;
        tracks = self.api.swap_playable(tracks).await;
        let tracks: Vec<Track> = tracks
            .into_iter()
            .enumerate()
            .map(|(index, track)| wire::track(track, index as u32))
            .collect();
        Ok(crate::distinct_covers(&tracks, wanted))
    }

    async fn track_radio(
        &self,
        track_id: &str,
        from: Option<&str>,
    ) -> Result<(Vec<Track>, Option<String>)> {
        if is_track_id(track_id) {
            return Ok((Vec::new(), None));
        }
        radio::station(&self.api, track_id, from).await
    }

    async fn search(&self, query: &str) -> Result<Vec<Track>> {
        let Some(soundcloud) = &self.soundcloud else {
            return self.search_youtube(query).await;
        };
        let (youtube, soundcloud) =
            tokio::join!(self.search_youtube(query), soundcloud.search(query));
        match (youtube, soundcloud) {
            (Ok(tracks), Ok(public)) => Ok(crate::soundcloud::blend(tracks, public)),
            (Ok(tracks), Err(error)) => {
                log::warn!("SoundCloud search unavailable: {error:#}");
                Ok(tracks)
            }
            (Err(_), Ok(public)) if !public.is_empty() => Ok(public),
            (Err(error), _) => Err(error),
        }
    }

    async fn search_artists(&self, query: &str) -> Result<Vec<SavedArtist>> {
        let (youtube, cloud) = tokio::join!(subscriptions::search(&self.api, query), async {
            match &self.soundcloud {
                Some(source) => tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    source.search_artists(query),
                )
                .await
                .context("SoundCloud artist search timed out")?,
                None => Ok(Vec::new()),
            }
        });
        match (youtube, cloud) {
            (Ok(mut youtube), Ok(cloud)) => {
                youtube.extend(cloud);
                Ok(youtube)
            }
            (Ok(youtube), Err(_)) => Ok(youtube),
            (Err(_), Ok(cloud)) if !cloud.is_empty() => Ok(cloud),
            (Err(error), _) => Err(error),
        }
    }

    async fn search_albums(&self, query: &str) -> Result<Vec<Album>> {
        let (youtube, cloud) = tokio::join!(self.api.search_albums(query), async {
            match &self.soundcloud {
                Some(source) => source.search_albums(query).await.unwrap_or_default(),
                None => Vec::new(),
            }
        });
        let mut albums: Vec<Album> = match youtube {
            Ok(albums) => albums.into_iter().map(wire::album).collect(),
            Err(error) if cloud.is_empty() => return Err(error),
            Err(_) => Vec::new(),
        };
        albums.extend(cloud);
        Ok(albums)
    }

    async fn search_playlists(&self, query: &str) -> Result<Vec<Playlist>> {
        Ok(self
            .api
            .search_playlists(query)
            .await?
            .into_iter()
            .map(|playlist| wire::playlist(playlist, false, false))
            .collect())
    }

    async fn home(&self) -> Result<HomeFeed> {
        let mut feed = genres::home(self.api.clone(), self.account.clone());
        let mut whole = HomeFeed::default();
        while let Some(lot) = feed.recv().await {
            whole = lot?;
        }
        Ok(whole)
    }

    async fn home_paged(&self) -> Result<Feed> {
        Ok(genres::home(self.api.clone(), self.account.clone()))
    }

    async fn genres(&self) -> Result<Vec<Genre>> {
        genres::genres(&self.api).await
    }

    async fn genre(&self, genre_id: &str) -> Result<GenreDetail> {
        genres::genre(&self.api, genre_id).await
    }
}

fn collect_thumbnails(node: &serde_json::Value) -> Vec<ytmusic::Thumbnail> {
    node.get("thumbnails")
        .and_then(serde_json::Value::as_array)
        .map(|thumbs| {
            thumbs
                .iter()
                .filter_map(|thumb| {
                    Some(ytmusic::Thumbnail {
                        url: thumb.get("url")?.as_str()?.to_string(),
                        width: thumb.get("width").and_then(serde_json::Value::as_u64)? as u32,
                        height: thumb.get("height").and_then(serde_json::Value::as_u64)? as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A playlist of the library as Sonora lists it: one the user made is theirs by name, and the
/// saved-episodes list YouTube keeps for podcasts is left out.
pub(crate) fn library_playlist(source: ytmusic::Playlist, account: &str) -> Option<Playlist> {
    if source.id == EPISODES {
        return None;
    }
    let mut playlist = wire::playlist(source, false, false);
    if playlist.owned && playlist.owner.is_empty() {
        playlist.owner = account.to_owned();
    }

    Some(playlist)
}
