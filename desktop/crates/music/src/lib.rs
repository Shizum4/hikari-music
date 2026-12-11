pub mod artwork;
mod audio;
pub mod blend;
pub mod credentials;
pub mod downloads;
pub mod engine;
pub mod equalizer;
pub mod escape;
pub mod import;
pub mod kugou;
pub mod local;
pub mod lrclib;
pub mod lyrics;
mod models;
pub mod musixmatch;
pub mod netease;
pub mod potoken;
pub mod progress;
pub mod remux;
pub mod scrobble;
mod sink;
pub mod soundcloud;
mod spectrum;
pub mod spotify;
mod stream;
pub mod takeout;
mod trim;
pub mod trouble;
pub mod youtube;

use std::collections::HashMap;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use async_trait::async_trait;
use time::format_description::well_known::Iso8601;
use time::parsing::Parsed;
use time::{Month, OffsetDateTime};

pub use blend::Blend;
pub use equalizer::Equalizer;
pub use models::{
    Album, AlbumCatalogue, AlbumDetail, Artist, ArtistCatalogue, ArtistProfile, ArtistRef,
    Contributor, Credit, Genre, GenreDetail, GenreItem, GenreSection, HomeFeed, Lyrics, LyricsHit,
    LyricsLane, LyricsLine, LyricsQuery, LyricsWord, PinOutcome, PinTarget, PinTargetKind,
    Playlist, PlaylistDetail, ReleaseType, RomanizedText, SavedArtist, Track, TrackKey, TrackTags,
    UserDetail, UserProfile, Voice, WritingSystem,
};
pub use spectrum::Spectrum;
pub use spotify::import_library as import_spotify_library;

pub const LOCAL_TRACK_PREFIX: &str = "local:";
pub const LOCAL_ALBUM_PREFIX: &str = "local-album:";
pub const LOCAL_ARTIST_PREFIX: &str = "local-artist:";
pub const LOCAL_PLAYLIST_PREFIX: &str = "local-playlist:";

pub const SUGGESTIONS: usize = 10;

pub fn is_local_id(id: &str) -> bool {
    id.starts_with(LOCAL_TRACK_PREFIX)
        || id.starts_with(LOCAL_ALBUM_PREFIX)
        || id.starts_with(LOCAL_ARTIST_PREFIX)
        || id.starts_with(LOCAL_PLAYLIST_PREFIX)
}

pub fn distinct_covers(tracks: &[Track], wanted: usize) -> Vec<String> {
    let mut covers: Vec<String> = Vec::with_capacity(wanted);
    for cover in tracks.iter().filter_map(|track| track.cover.as_deref()) {
        if covers.len() == wanted {
            break;
        }
        if !covers.iter().any(|kept| kept == cover) {
            covers.push(cover.to_owned());
        }
    }

    covers
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Track,
    Album,
    Artist,
    Playlist,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Playing,
    Paused,
    Stopped,
}

#[async_trait]
pub trait MusicApi: Send + Sync {
    fn alive(&self) -> bool {
        true
    }

    fn share_url(&self, kind: MediaKind, id: &str) -> Option<String>;
    async fn profile(&self) -> Result<UserProfile>;

    async fn user(&self, _user_id: &str) -> Result<UserDetail> {
        anyhow::bail!("user profiles are not supported")
    }

    async fn artist(&self, artist_id: &str) -> Result<Artist>;

    async fn artist_catalogue(
        &self,
        _artist_id: &str,
        _known: &[Track],
    ) -> Result<ArtistCatalogue> {
        Ok(ArtistCatalogue::default())
    }

    async fn artist_profile(&self, artist_id: &str) -> Result<ArtistProfile>;
    async fn artist_images(&self, ids: Vec<String>) -> Result<HashMap<String, String>>;

    async fn saved_tracks(&self) -> Result<Vec<Track>>;

    async fn saved_tracks_paged(&self) -> Result<Pages<Track>> {
        Ok(whole(self.saved_tracks().await?))
    }

    async fn all_tracks(&self) -> Result<Vec<Track>> {
        Ok(Vec::new())
    }

    async fn all_tracks_paged(&self) -> Result<Pages<Track>> {
        Ok(whole(self.all_tracks().await?))
    }

    async fn set_track_saved(&self, track_id: &str, saved: bool) -> Result<()>;

    async fn track_tags(&self, _track_id: &str) -> Result<TrackTags> {
        anyhow::bail!("this provider cannot edit tags")
    }

    async fn set_track_tags(&self, _track_id: &str, _tags: TrackTags) -> Result<()> {
        anyhow::bail!("this provider cannot edit tags")
    }

    async fn download(&self, _track_id: &str) -> Result<downloads::Download> {
        anyhow::bail!("downloads are not supported")
    }
    async fn download_with_progress(
        &self,
        id: &str,
        progress: &downloads::Progress<'_>,
    ) -> Result<downloads::Download> {
        let download = self.download(id).await?;
        progress(
            download.bytes.len() as u64,
            Some(download.bytes.len() as u64),
        );
        Ok(download)
    }

    async fn music_video(&self, _track: &Track) -> Result<Option<String>> {
        Ok(None)
    }

    async fn resolve_share_url(&self, kind: MediaKind, id: &str) -> Option<String> {
        self.share_url(kind, id)
    }

    async fn track(&self, track_id: &str) -> Result<Track>;

    async fn preferred_track(&self, _track: &Track) -> Result<Option<Track>> {
        Ok(None)
    }

    async fn delete_track_file(&self, _track_id: &str) -> Result<()> {
        anyhow::bail!("this provider does not support file deletion")
    }
    async fn track_playcount(&self, track_id: &str) -> Result<Option<u64>>;

    async fn report(&self, _track_id: &str, _report: Report, _position: Duration) -> Result<()> {
        Ok(())
    }

    async fn played(&self, _track_id: &str, _at: SystemTime) -> Result<()> {
        Ok(())
    }

    async fn report_play(&self, _track_id: &str) -> Result<()> {
        Ok(())
    }

    async fn recently_played(&self) -> Result<Vec<Track>> {
        Ok(Vec::new())
    }

    async fn playlists(&self) -> Result<Vec<Playlist>>;
    async fn set_pinned(&self, _uri: &str, _pinned: bool) -> Result<PinOutcome> {
        anyhow::bail!("pinning is not supported")
    }

    async fn pin_targets(&self) -> Result<Option<Vec<PinTarget>>> {
        Ok(None)
    }

    fn pin_uri(&self, _kind: PinTargetKind, _id: &str) -> Option<String> {
        None
    }
    async fn create_playlist(&self, name: &str) -> Result<String>;
    async fn rename_playlist(&self, playlist_id: &str, name: &str) -> Result<()>;
    async fn delete_playlist(&self, playlist_id: &str) -> Result<()>;
    async fn remove_playlist_from_library(&self, playlist_id: &str) -> Result<()>;
    async fn add_playlist_to_library(&self, playlist_id: &str) -> Result<()>;

    async fn set_in_library(&self, _kind: MediaKind, _id: &str, _present: bool) -> Result<()> {
        anyhow::bail!("this provider has no library apart from its favorites")
    }
    async fn set_playlist_public(&self, playlist_id: &str, public: bool) -> Result<()>;
    async fn add_track_to_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()>;
    async fn remove_track_from_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()>;
    async fn saved_albums(&self) -> Result<Vec<Album>>;

    async fn all_albums(&self) -> Result<Vec<Album>> {
        Ok(Vec::new())
    }

    async fn saved_albums_paged(&self) -> Result<Pages<Album>> {
        Ok(whole(self.saved_albums().await?))
    }

    async fn all_albums_paged(&self) -> Result<Pages<Album>> {
        Ok(whole(self.all_albums().await?))
    }

    async fn set_album_saved(&self, album_id: &str, saved: bool) -> Result<()>;
    async fn saved_artists(&self) -> Result<Vec<SavedArtist>>;

    async fn all_artists(&self) -> Result<Vec<SavedArtist>> {
        Ok(Vec::new())
    }

    async fn saved_artists_paged(&self) -> Result<Pages<SavedArtist>> {
        Ok(whole(self.saved_artists().await?))
    }

    async fn all_artists_paged(&self) -> Result<Pages<SavedArtist>> {
        Ok(whole(self.all_artists().await?))
    }

    async fn set_artist_saved(&self, artist_id: &str, saved: bool) -> Result<()>;
    async fn album(&self, album_id: &str) -> Result<AlbumDetail>;
    async fn album_tracks(&self, album_id: &str) -> Result<Vec<Track>>;

    async fn album_catalogue(
        &self,
        _album_id: &str,
        _artist_id: Option<&str>,
    ) -> Result<AlbumCatalogue> {
        Ok(AlbumCatalogue::default())
    }
    async fn playlist(&self, playlist_id: &str) -> Result<PlaylistDetail>;
    async fn playlist_continuation(
        &self,
        _continuation: &str,
    ) -> Result<(Vec<Track>, Option<String>)> {
        anyhow::bail!("playlist pagination is not supported")
    }

    async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<Track>>;
    async fn playlist_covers(&self, playlist_id: &str, wanted: usize) -> Result<Vec<String>>;
    async fn track_radio(
        &self,
        track_id: &str,
        from: Option<&str>,
    ) -> Result<(Vec<Track>, Option<String>)>;

    async fn search(&self, query: &str) -> Result<Vec<Track>>;

    async fn search_artists(&self, _query: &str) -> Result<Vec<SavedArtist>> {
        Ok(Vec::new())
    }

    async fn search_albums(&self, _query: &str) -> Result<Vec<Album>> {
        Ok(Vec::new())
    }

    async fn search_playlists(&self, _query: &str) -> Result<Vec<Playlist>> {
        Ok(Vec::new())
    }

    async fn home(&self) -> Result<HomeFeed> {
        Ok(HomeFeed::default())
    }

    async fn home_paged(&self) -> Result<Feed> {
        Ok(at_once(self.home().await?))
    }

    async fn name_home_playlists(&self, sections: Vec<GenreSection>) -> Vec<GenreSection> {
        sections
    }

    async fn genres(&self) -> Result<Vec<Genre>> {
        Ok(Vec::new())
    }

    async fn genre(&self, _genre_id: &str) -> Result<GenreDetail> {
        Ok(GenreDetail::default())
    }
}

#[async_trait]
pub trait LyricsProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn search(&self, query: &LyricsQuery) -> Result<Vec<LyricsHit>>;
}

#[derive(Clone, Debug)]
pub struct PlaybackConfig {
    pub normalisation: bool,
    pub gapless: bool,
    pub position_interval: Duration,
    pub gain: f32,
    pub equalizer: Equalizer,
    pub blend: Blend,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackEvent {
    Loading {
        id: Option<String>,
        at: Duration,
    },
    Playing {
        id: Option<String>,
        at: Duration,
    },
    Paused {
        id: Option<String>,
        at: Duration,
    },
    Position {
        id: Option<String>,
        at: Duration,
    },
    Seeked {
        id: Option<String>,
        at: Duration,
    },
    Length {
        id: Option<String>,
        duration: Duration,
    },
    Downloaded {
        id: Option<String>,
    },
    Ended {
        id: Option<String>,
    },
    Unavailable {
        id: Option<String>,
    },
    Throttled {
        id: Option<String>,
    },
    Refused,
    Gated,
    OutputChanged,
}

impl PlaybackEvent {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Loading { id, .. }
            | Self::Playing { id, .. }
            | Self::Paused { id, .. }
            | Self::Position { id, .. }
            | Self::Seeked { id, .. }
            | Self::Length { id, .. }
            | Self::Downloaded { id }
            | Self::Ended { id, .. }
            | Self::Unavailable { id, .. }
            | Self::Throttled { id } => id.as_deref(),
            _ => None,
        }
    }
}

pub trait Player: Send + Sync {
    fn load(&self, track_id: &str, at: Duration, seamless: bool) -> Result<()>;

    fn load_paused_at(&self, track_id: &str, at: Duration) -> Result<()>;

    fn preload(&self, track_id: &str, segue: bool) -> Result<()>;
    fn play(&self);
    fn pause(&self);

    fn seek(&self, position: Duration);
    fn set_gain(&self, gain: f32);

    fn spectrum(&self) -> Option<Spectrum> {
        None
    }
}

#[async_trait]
pub trait PlaybackEvents: Send {
    async fn next(&mut self) -> Option<PlaybackEvent>;
}

pub trait PlaybackFactory: Send + Sync {
    fn start(&self, config: PlaybackConfig) -> (Box<dyn Player>, Box<dyn PlaybackEvents>);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    Saved,
    Catalog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub follow_artists: bool,
    pub radio: bool,
    pub playcounts: bool,
    pub library: bool,
    pub downloads: bool,
    pub pins: bool,
}

impl Capabilities {
    pub const ALL: Self = Self {
        follow_artists: true,
        radio: true,
        playcounts: true,
        library: false,
        downloads: false,
        pins: false,
    };

    pub const NONE: Self = Self {
        follow_artists: false,
        radio: false,
        playcounts: false,
        library: false,
        downloads: false,
        pins: false,
    };
}

pub struct ProviderSession {
    pub profile: UserProfile,
    pub api: Arc<dyn MusicApi>,
    pub playback: Arc<dyn PlaybackFactory>,
    pub shape: Shape,
    pub authenticated: bool,
    pub capabilities: Capabilities,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
    Default,
    Anonymous,
    Secret,
    Path(Vec<PathBuf>),
    Credentials {
        server: String,
        username: String,
        password: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInProblem {
    Premium,
    Region,
    Credentials,
    Network,
    Cancelled,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignInFailure(pub SignInProblem);

impl std::fmt::Display for SignInFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let reason = match self.0 {
            SignInProblem::Premium => "the account has no Spotify Premium",
            SignInProblem::Region => "the account is out of its home region",
            SignInProblem::Credentials => "the stored credentials are no longer valid",
            SignInProblem::Network => "the provider could not be reached",
            SignInProblem::Cancelled => "authorization was cancelled in the browser",
            SignInProblem::Refused => "Spotify refused the session",
        };
        write!(f, "{reason}")
    }
}

impl std::error::Error for SignInFailure {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountChoice {
    pub id: String,
    pub name: String,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInPrompt {
    Accounts(Vec<AccountChoice>),
    Code { code: String, url: String },
    Url(String),
    Secret,
}

pub type PromptSink = Arc<dyn Fn(SignInPrompt) + Send + Sync>;
pub type InputSource = tokio::sync::mpsc::UnboundedReceiver<String>;

pub struct Page<T> {
    pub total: Option<usize>,
    pub items: Vec<T>,
}

pub type Pages<T> = tokio::sync::mpsc::Receiver<Result<Page<T>>>;

pub type Feed = tokio::sync::mpsc::Receiver<Result<HomeFeed>>;

pub fn at_once(feed: HomeFeed) -> Feed {
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    sender.try_send(Ok(feed)).ok();
    receiver
}

pub fn whole<T: Send + 'static>(items: Vec<T>) -> Pages<T> {
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    let total = Some(items.len());
    sender.try_send(Ok(Page { total, items })).ok();
    receiver
}

#[async_trait]
pub trait MusicProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn slug(&self) -> &'static str;

    fn forget_scan(&self) {}
    fn playback_factory(&self) -> Option<Arc<dyn PlaybackFactory>> {
        None
    }
    fn track_from_path(&self, _path: &Path) -> Option<Track> {
        None
    }
    fn likes_playlist(&self) -> Option<String> {
        None
    }
    fn sign_in_options(&self) -> Vec<SignIn>;
    fn stored(&self) -> bool;
    fn stored_guest(&self) -> bool {
        false
    }
    fn location(&self) -> Option<String> {
        None
    }
    fn reach(&self) -> Option<String> {
        None
    }
    fn listening_to(&self) -> &'static str {
        self.name()
    }
    fn protected(&self) -> bool {
        false
    }
    fn public_art(&self) -> bool {
        false
    }
    async fn restore(&self) -> Result<Option<ProviderSession>>;
    async fn sign_in(
        &self,
        method: SignIn,
        prompt: PromptSink,
        input: InputSource,
    ) -> Result<ProviderSession>;
    fn abandon(&self) {}
    fn sign_out(&self);
}

pub fn iso_8601_to_epoch(value: Option<&str>) -> Option<i64> {
    let time_str = value?.as_bytes();
    let defaults = Parsed::new()
        .with_month(Month::January)
        .and_then(|d| d.with_day(NonZero::<u8>::new(1)?))
        .and_then(|d| d.with_hour_24(0))
        .and_then(|d| d.with_minute(0))
        .and_then(|d| d.with_second(0))
        .and_then(|d| d.with_subsecond(0))
        .and_then(|d| d.with_offset_hour(0))
        .and_then(|d| d.with_offset_minute_signed(0))
        .and_then(|d| d.with_offset_second_signed(0))?;
    let timestamp = OffsetDateTime::parse_with_defaults(time_str, &Iso8601::PARSING, defaults)
        .ok()?
        .unix_timestamp();
    Some(timestamp)
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn iso_8601_to_epoch_parses_correctly() {
        assert_eq!(iso_8601_to_epoch(None), None);
        assert_eq!(iso_8601_to_epoch(Some("")), None);
        assert_eq!(iso_8601_to_epoch(Some("malformed")), None);

        assert_eq!(iso_8601_to_epoch(Some("1970-01-01")), Some(0));
        assert_eq!(iso_8601_to_epoch(Some("1970-01-01T00:00:00")), Some(0));
        assert_eq!(iso_8601_to_epoch(Some("1970-01-01T00:00:00Z")), Some(0));
        assert_eq!(
            iso_8601_to_epoch(Some("1970-01-01T00:00:00+00:00")),
            Some(0)
        );

        assert_eq!(
            iso_8601_to_epoch(Some("2021-03-20")),
            Some(datetime!(2021-03-20 00:00:00 UTC).unix_timestamp())
        );
        assert_eq!(
            iso_8601_to_epoch(Some("2021-03-20T13:45:07")),
            Some(datetime!(2021-03-20 13:45:07 UTC).unix_timestamp())
        );
        assert_eq!(
            iso_8601_to_epoch(Some("2021-03-20T13:45:07.123456")),
            Some(datetime!(2021-03-20 13:45:07 UTC).unix_timestamp())
        );
        assert_eq!(
            iso_8601_to_epoch(Some("2021-03-20T13:45:07Z")),
            Some(datetime!(2021-03-20 13:45:07 UTC).unix_timestamp())
        );
        assert_eq!(
            iso_8601_to_epoch(Some("2021-03-20T13:45:07+00:00")),
            Some(datetime!(2021-03-20 13:45:07 UTC).unix_timestamp())
        );
        assert_eq!(
            iso_8601_to_epoch(Some("2021-03-20T10:45:07-03:00")),
            Some(datetime!(2021-03-20 13:45:07 UTC).unix_timestamp())
        );
    }
}
