//! Hikari Music's own library: per-profile likes, playlists, history and downloads, kept as
//! protocol profile documents plus a device-local file table (see `store`). The Library is
//! virtual: liking a song or putting it in a playlist lists it without downloading anything.
//! Files arrive only when the user asks for them, or through an import.

pub mod doc;
pub mod store;
pub mod taste;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Entity, Task};
use music::import::ImportPlan;
use music::{Album, MusicApi, Playlist, ReleaseType, SavedArtist, Track};

use crate::downloads::DownloadEvent;
use crate::playback::PlaybackEvent;
use crate::{Downloads, Io, Outcome, Playback, Profiles, Session, SessionEvent, Toasts, join};
use doc::DocRef;
use music::youtube::account::AccountMode;
use store::{DOWNLOADED, IMPORTED, OWN_PLAYLIST, Store, collection_reason, key_of};

pub use store::FileEntry;

/// How often followed playlists are checked for new songs while the app runs.
const SYNC_EVERY: Duration = Duration::from_secs(3 * 60 * 60);
/// How often the window re-reads the profile document the hub may have changed.
const HUB_POLL: Duration = Duration::from_secs(5);
static ALBUM_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

pub struct Vault {
    store: Store,
    profiles: Entity<Profiles>,
    session: Entity<Session>,
    downloads: Entity<Downloads>,
    io: Io,
    last_played: Option<(String, String)>,
    importing: Option<Task<()>>,
    moving_music: bool,
    _sync: Task<()>,
}

impl Vault {
    pub fn new(
        profiles: Entity<Profiles>,
        session: Entity<Session>,
        downloads: Entity<Downloads>,
        playback: Entity<Playback>,
        io: Io,
        cx: &mut Context<Self>,
    ) -> Self {
        let dir = dirs::state_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("hikari-music")
            .join("library");
        let store = Store::load(dir, music::downloads::music_dir());

        cx.subscribe(&downloads, |this, _, event, cx| match event {
            DownloadEvent::Finished { id, path } => {
                this.store.placed(id, path);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&playback, |this, playback, event, cx| {
            if let PlaybackEvent::StartedPlayback = event
                && let Some(track) = playback.read(cx).track()
                && let Some(id) = track.id.clone()
            {
                let profile = this.profile(cx);
                if this
                    .last_played
                    .as_ref()
                    .is_none_or(|last| last.0 != profile || last.1 != id)
                {
                    this.store.played(&profile, track);
                    this.last_played = Some((profile, id));
                }
            }
        })
        .detach();
        cx.observe(&profiles, |this, profiles, cx| {
            let current = profiles.read(cx).current().clone();
            this.store.name_profile(&current.id, &current.name);
            cx.notify();
        })
        .detach();
        cx.subscribe(&session, |this, session, event, cx| {
            if matches!(event, SessionEvent::SignedIn) && session.read(cx).client().is_some() {
                this.resume(cx);
                this.sync_playlists(cx);
                // Full mode keeps the Library merged with the account at every start
                if account_mode() == Some(AccountMode::Full) {
                    this.import_account(false, cx);
                }
            }
        })
        .detach();
        let _sync = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SYNC_EVERY).await;
                if this.update(cx, |this, cx| this.sync_playlists(cx)).is_err() {
                    break;
                }
            }
        });
        // The hub merges phone edits into the same files; pick them up while the window runs.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(HUB_POLL).await;
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let mut vault = Self {
            store,
            profiles,
            session,
            downloads,
            io,
            last_played: None,
            importing: None,
            moving_music: false,
            _sync,
        };
        let current = vault.profiles.read(cx).current().clone();
        vault.store.name_profile(&current.id, &current.name);
        vault
    }

    /// Merges in what the hub received from other devices. Library edits stay virtual; nothing
    /// is downloaded here.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.session.read(cx).provider_slug() == Some("spotify") {
            return;
        }
        let profile = self.profile(cx);
        let changed = self.store.refresh(&profile);
        if changed {
            cx.notify();
        }
    }

    /// The current profile's local id.
    pub fn profile(&self, cx: &gpui::App) -> String {
        self.profiles.read(cx).current_id().to_owned()
    }

    /// The current profile's sync id (its document's `profile.id`), which the hub knows it by.
    pub fn sync_id(&mut self, cx: &gpui::App) -> String {
        let profile = self.profile(cx);
        self.store.doc(&profile).profile.id.clone()
    }

    pub fn music_root(&self) -> &std::path::Path {
        self.store.root()
    }

    // What the Library shows.

    /// The current profile's Library, downloaded or virtual, newest first.
    pub fn tracks(&mut self, cx: &gpui::App) -> Vec<Track> {
        let profile = self.profile(cx);
        let doc = self.store.doc(&profile);
        let likes = doc.likes.songs.clone();
        let downloads = doc.downloads.clone();
        let mut rows: Vec<_> = self
            .store
            .library(&profile)
            .into_iter()
            .map(|entry| {
                let mut track = entry.track.clone();
                let at = track.id.as_deref().and_then(|id| {
                    let key = store::key_of(id);
                    [likes.get(&key), downloads.get(&key)]
                        .into_iter()
                        .flatten()
                        .find_map(|entry| match entry {
                            doc::Entry::Live { at, .. } if *at > 0 => Some(*at),
                            _ => None,
                        })
                });
                if let Some(at) = at {
                    track.added_at = Some(seconds(at));
                }
                let sort_at = at
                    .map(i128::from)
                    .or_else(|| track.added_at.map(|seconds| i128::from(seconds) * 1000));
                (sort_at, track)
            })
            .collect();
        rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        rows.into_iter().map(|(_, track)| track).collect()
    }

    /// The file a song of the current Library is kept in, once downloaded.
    pub fn file(&self, track_id: &str, cx: &gpui::App) -> Option<PathBuf> {
        let entry = self.store.entry(track_id)?;
        if !entry
            .holders
            .contains_key(self.profiles.read(cx).current_id())
        {
            return None;
        }
        self.store.absolute(entry).filter(|path| path.is_file())
    }

    pub fn liked_tracks(&mut self, cx: &gpui::App) -> Vec<Track> {
        let profile = self.profile(cx);
        let songs = self.store.doc(&profile).likes.songs.clone();
        newest_first(&songs)
            .into_iter()
            .map(|(at, item)| {
                let mut track = self
                    .store
                    .entry(&item.id)
                    .map(|entry| entry.track.clone())
                    .unwrap_or_else(|| store::app_track(item));
                track.added_at = (at > 0).then(|| seconds(at));
                track
            })
            .collect()
    }

    /// The current profile's Home sections from its own likes and history: from your likes,
    /// played most, back in rotation, each as app tracks.
    pub fn taste(&mut self, cx: &gpui::App) -> [Vec<Track>; 3] {
        let profile = self.profile(cx);
        let taste = taste::taste(self.store.doc(&profile), store::now());
        [taste.from_likes, taste.played_most, taste.back_in_rotation].map(|tracks| {
            tracks
                .iter()
                .map(|item| {
                    self.store
                        .entry(&store::app_track(item).id.unwrap_or_default())
                        .map(|entry| entry.track.clone())
                        .unwrap_or_else(|| store::app_track(item))
                })
                .collect()
        })
    }

    pub(crate) fn recommendation_seeds(&mut self, cx: &gpui::App) -> (Vec<String>, std::collections::HashSet<String>) {
        let profile = self.profile(cx);
        let doc = self.store.doc(&profile);
        let recent = doc.history.iter().take(100);
        let heard = recent.clone().filter(|play| play.track.source == "yt").map(|play| play.track.id.clone()).collect();
        let mut ids = std::collections::HashSet::new();
        let seeds = recent.map(|play| &play.track)
            .chain(newest_first(&doc.likes.songs).into_iter().map(|(_, track)| track))
            .filter(|track| track.source == "yt" && ids.insert(track.id.clone()))
            .take(3)
            .map(|track| track.id.clone())
            .collect();
        (seeds, heard)
    }

    pub fn liked_albums(&mut self, cx: &gpui::App) -> Vec<Album> {
        let profile = self.profile(cx);
        let likes = &self.store.doc(&profile).likes.albums;
        newest_first(likes)
            .into_iter()
            .map(|(at, item)| Album {
                added_at: Some(seconds(at)),
                ..album_of(item)
            })
            .collect()
    }

    pub fn liked_artists(&mut self, cx: &gpui::App) -> Vec<SavedArtist> {
        let profile = self.profile(cx);
        let likes = &self.store.doc(&profile).likes.artists;
        newest_first(likes)
            .into_iter()
            .map(|(at, item)| SavedArtist {
                id: item.id.clone(),
                name: item.title.clone(),
                cover: item.cover.clone(),
                added_at: Some(seconds(at)),
            })
            .collect()
    }

    /// The current profile's own playlists as the app's playlists, newest first.
    pub fn playlists(&mut self, cx: &gpui::App) -> Vec<Playlist> {
        let profile = self.profile(cx);
        let owner = self.profiles.read(cx).current().name.clone();
        let mut playlists: Vec<(u64, Playlist)> = self
            .store
            .playlists(&profile)
            .into_iter()
            .map(|(id, playlist)| {
                (
                    playlist.at,
                    Playlist {
                        id,
                        name: playlist.name,
                        owner: owner.clone(),
                        owner_id: profile.clone(),
                        owned: true,
                        collaborative: false,
                        blend: false,
                        public: false,
                        cover: playlist.items.iter().find_map(|item| item.cover.clone()),
                        track_count: playlist.items.len() as u32,
                        modified_at: None,
                    },
                )
            })
            .collect();
        playlists.sort_by(|a, b| b.0.cmp(&a.0));
        playlists
            .into_iter()
            .map(|(_, playlist)| playlist)
            .collect()
    }

    /// An own playlist's songs, with full metadata where the file table has it.
    pub fn playlist_tracks(&mut self, id: &str, cx: &gpui::App) -> Option<Vec<Track>> {
        if is_liked_playlist(id) {
            return Some(self.liked_tracks(cx));
        }
        let profile = self.profile(cx);
        let playlist = self.store.playlist(&profile, id)?;
        Some(
            playlist
                .items
                .iter()
                .map(|item| {
                    self.store
                        .entry(&item.id)
                        .map(|entry| entry.track.clone())
                        .unwrap_or_else(|| store::app_track(item))
                })
                .collect(),
        )
    }

    /// Whether an own playlist follows a remote one and is kept in sync with it.
    pub fn following(&self, id: &str, cx: &gpui::App) -> Option<bool> {
        let profile = self.profile(cx);
        let playlist = self.store.peek(&profile)?.playlists.get(id)?.live()?;
        playlist.source_id.as_ref().map(|_| playlist.keep_in_sync)
    }

    /// Whether the current profile's Library holds the song, downloaded or on its way.
    pub fn holds(&self, track_id: &str, cx: &gpui::App) -> bool {
        let profile = self.profile(cx);
        self.store
            .entry(track_id)
            .is_some_and(|entry| entry.holders.contains_key(&profile))
    }

    pub fn is_downloading(&self, track_id: &str, cx: &gpui::App) -> bool {
        self.downloads.read(cx).is_downloading(track_id)
    }

    // Likes.

    pub fn like_track(&mut self, track: Track, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.like_track(&profile, &single(track));
        cx.notify();
    }

    pub fn unlike_track(&mut self, track_id: &str, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.unlike_track(&profile, track_id);
        cx.notify();
    }

    /// Likes an album and lists all of it, without downloading it.
    pub fn like_album(&mut self, album: Album, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        let item = ref_of(&album.id, &album.name, &album.artists, album.cover.clone());
        let key = item.key();
        self.store.like_collection(&profile, "album", item);
        cx.notify();
        self.hold_album(
            profile,
            album.id,
            collection_reason("album", &key),
            Some(key),
            cx,
        );
    }

    pub fn unlike_album(&mut self, id: &str, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.unlike_collection(&profile, "album", &key_of(id));
        cx.notify();
    }

    pub fn like_artist(&mut self, artist: SavedArtist, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        let item = ref_of(&artist.id, &artist.name, "", artist.cover.clone());
        self.store.like_collection(&profile, "artist", item);
        cx.notify();
    }

    pub fn unlike_artist(&mut self, id: &str, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store
            .unlike_collection(&profile, "artist", &key_of(id));
        cx.notify();
    }

    pub fn liked_playlist(&mut self, id: &str, cx: &gpui::App) -> bool {
        let profile = self.profile(cx);
        self.store
            .liked_collection(&profile, "playlist", &key_of(id))
    }

    /// Likes a remote playlist: it is followed as an own copy, without downloading it.
    pub fn like_playlist(&mut self, playlist: Playlist, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        let item = ref_of(
            &playlist.id,
            &playlist.name,
            &playlist.owner,
            playlist.cover.clone(),
        );
        self.store.like_collection(&profile, "playlist", item);
        self.follow_playlist(playlist, false, cx);
    }

    /// Unlikes a remote playlist and lets go of the copies that follow it.
    pub fn unlike_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        let key = key_of(id);
        self.store.unlike_collection(&profile, "playlist", &key);
        for (own, playlist) in self.store.playlists(&profile) {
            if playlist.source_id.as_deref() == Some(key.as_str()) {
                self.store.delete_playlist(&profile, &own);
            }
        }
        cx.notify();
    }

    // Tools.

    /// Downloads `tracks` into the current profile's Library without liking them.
    pub fn download(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.download_for(&profile, tracks.into_iter().map(single).collect(), false, cx);
    }

    pub fn download_now(&mut self, track: Track, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.download_for(&profile, vec![single(track)], true, cx);
    }

    /// Holds an open album's tracks in the displayed order, preserving their album numbers.
    pub fn download_album_tracks(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.download_for(&profile, tracks, false, cx);
    }

    fn download_for(&mut self, profile: &str, tracks: Vec<Track>, priority: bool, cx: &mut Context<Self>) {
        self.store.defer();
        let wanted: Vec<Track> = tracks
            .into_iter()
            .filter(|track| {
                track.playable
                    && track
                        .id
                        .as_deref()
                        .is_some_and(|id| !music::is_local_id(id))
            })
            .filter(|track| self.store.hold(profile, track, DOWNLOADED))
            .collect();
        self.store.flush();
        self.fetch_requested(wanted, priority, cx);
        cx.notify();
    }

    pub fn download_album(&mut self, album_id: String, cx: &mut Context<Self>) {
        self.hold_album(self.profile(cx), album_id, DOWNLOADED.to_owned(), None, cx);
    }

    /// Downloads the artist's discography and their top songs.
    pub fn download_artist(&mut self, artist_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client(cx) else {
            return;
        };
        let profile = self.profile(cx);
        let io = self.io.clone();
        cx.spawn(async move |this, cx| {
            let result = join(io.spawn(async move {
                let (artist, catalogue) = tokio::join!(
                    client.artist(&artist_id),
                    client.artist_catalogue(&artist_id, &[]),
                );
                let mut albums = Vec::new();
                let mut songs = Vec::new();
                let artist = artist
                    .inspect_err(|error| log::warn!("vault: cannot read the artist: {error:#}"));
                if let Ok(artist) = artist {
                    songs = artist.top_tracks;
                    albums = artist.albums;
                }
                match catalogue {
                    Ok(catalogue) => albums.extend(catalogue.albums),
                    Err(error) => log::warn!("vault: cannot read the full discography: {error:#}"),
                }
                let mut seen = std::collections::HashSet::new();
                albums.retain(|album| seen.insert(album.id.clone()));
                Ok((songs, albums))
            }))
            .await;
            if let Ok((songs, albums)) = result {
                this.update(cx, |this, cx| {
                    this.download_for(&profile, songs.into_iter().map(single).collect(), false, cx);
                    for album in albums {
                        this.hold_album(profile.clone(), album.id, DOWNLOADED.to_owned(), None, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Downloads a remote playlist as an own copy that follows it.
    pub fn download_playlist(
        &mut self,
        playlist: Playlist,
        tracks: Vec<Track>,
        cx: &mut Context<Self>,
    ) {
        self.download(tracks, cx);
        self.follow_playlist(playlist, false, cx);
    }

    /// Follows a remote playlist as an own copy; `download` also fetches its songs.
    fn follow_playlist(&mut self, playlist: Playlist, download: bool, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        let source = key_of(&playlist.id);
        let existing = self
            .store
            .playlists(&profile)
            .into_iter()
            .find(|(_, own)| own.source_id.as_deref() == Some(source.as_str()))
            .map(|(id, _)| id);
        let own = existing.unwrap_or_else(|| {
            self.store
                .create_playlist(&profile, &playlist.name, Some(source))
        });
        cx.notify();
        self.refresh_copy(profile, own, playlist.id, download, cx);
    }

    /// Turns "Keep in sync" on or off for an own copy of a remote playlist.
    pub fn set_keep_in_sync(&mut self, id: &str, keep: bool, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.set_keep_in_sync(&profile, id, keep);
        cx.notify();
        if keep {
            self.sync_playlists(cx);
        }
    }

    /// Fetches the songs added to every followed playlist kept in sync, for every profile.
    pub fn sync_playlists(&mut self, cx: &mut Context<Self>) {
        if self.session.read(cx).provider_slug() == Some("spotify") {
            return;
        }
        let profiles: Vec<String> = self
            .profiles
            .read(cx)
            .all()
            .iter()
            .map(|p| p.id.clone())
            .collect();
        for profile in profiles {
            for (own, playlist) in self.store.playlists(&profile) {
                if let (true, Some(source)) = (playlist.keep_in_sync, playlist.source_id) {
                    let remote = source.split_once(':').map_or(source.as_str(), |(_, id)| id);
                    self.refresh_copy(profile.clone(), own, remote.to_owned(), true, cx);
                }
            }
        }
    }

    pub fn can_forget(&self, track_id: &str, cx: &gpui::App) -> bool {
        self.store
            .can_forget(self.profiles.read(cx).current_id(), &key_of(track_id))
    }

    /// Removes direct holds and preserves playlist or album membership.
    pub fn forget(&mut self, track_id: &str, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.forget(&profile, &key_of(track_id));
        cx.notify();
    }

    // Own playlists.

    pub fn create_playlist(
        &mut self,
        name: &str,
        tracks: Vec<Track>,
        cx: &mut Context<Self>,
    ) -> String {
        let profile = self.profile(cx);
        let id = self.store.create_playlist(&profile, name, None);
        self.add_to_playlist(&id, tracks, cx);
        cx.notify();
        id
    }

    pub fn rename_playlist(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.rename_playlist(&profile, id, name);
        cx.notify();
    }

    pub fn add_to_playlist(&mut self, id: &str, tracks: Vec<Track>, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        let tracks: Vec<Track> = tracks.into_iter().map(single).collect();
        if let Some(remote) = self.account_playlist(&profile, id) {
            let songs: Vec<String> = tracks.iter().filter_map(|track| track.id.clone()).collect();
            self.push(cx, move |client| {
                Box::pin(async move {
                    for song in songs {
                        client.add_track_to_playlist(&remote, &song).await?;
                    }
                    Ok(())
                })
            });
        }
        self.add_for(&profile, id, &tracks, false, cx);
    }

    fn add_for(
        &mut self,
        profile: &str,
        id: &str,
        tracks: &[Track],
        download: bool,
        cx: &mut Context<Self>,
    ) {
        self.store.defer();
        let wanted = self.store.add_to_playlist(profile, id, tracks);
        self.store.flush();
        if download {
            self.fetch(wanted, cx);
        }
        cx.notify();
    }

    /// Adds an album's songs to an own playlist, reading them first.
    pub fn add_album_to_playlist(&mut self, id: String, album_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client(cx) else {
            return;
        };
        let profile = self.profile(cx);
        let io = self.io.clone();
        let task = cx.spawn(async move |this, cx| {
            let tracks = join(io.spawn(async move { client.album_tracks(&album_id).await })).await;
            match tracks {
                Ok(tracks) => {
                    this.update(cx, |this, cx| {
                        this.add_for(&profile, &id, &tracks, false, cx)
                    })
                    .ok();
                }
                Err(error) => log::warn!("vault: cannot read the album: {error:#}"),
            }
        });
        task.detach();
    }

    pub fn remove_from_playlist(&mut self, id: &str, track_ids: &[String], cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        if let Some(remote) = self.account_playlist(&profile, id) {
            let songs = track_ids.to_vec();
            self.push(cx, move |client| {
                Box::pin(async move {
                    for song in songs {
                        client.remove_track_from_playlist(&remote, &song).await?;
                    }
                    Ok(())
                })
            });
        }
        self.store.remove_from_playlist(&profile, id, track_ids);
        cx.notify();
    }

    pub fn move_in_playlist(&mut self, id: &str, from: usize, to: usize, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.move_in_playlist(&profile, id, from, to);
        cx.notify();
    }

    pub fn delete_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        if let Some(source) = self
            .store
            .playlist(&profile, id)
            .and_then(|list| list.source_id)
        {
            self.store.unlike_collection(&profile, "playlist", &source);
        }
        self.store.delete_playlist(&profile, id);
        cx.notify();
    }

    // Settings.

    pub fn keeps_on_unlike(&mut self, cx: &gpui::App) -> bool {
        let profile = self.profile(cx);
        self.store.keeps_on_unlike(&profile)
    }

    pub fn set_keeps_on_unlike(&mut self, keep: bool, cx: &mut Context<Self>) {
        let profile = self.profile(cx);
        self.store.set_keeps_on_unlike(&profile, keep);
        cx.notify();
    }

    // Import.

    pub fn importing(&self) -> bool {
        self.importing.is_some()
    }

    /// Reads the connected YouTube Music account's library and merges it into the current
    /// profile (see `apply_account`), without downloading. In Import mode the account is
    /// forgotten afterwards. `announce` toasts the outcome.
    pub fn import_account(&mut self, announce: bool, cx: &mut Context<Self>) {
        if self.importing.is_some() {
            return;
        }
        let Some(account) = music::youtube::account::load() else {
            return;
        };
        let profile = self.profile(cx);
        let io = self.io.clone();
        self.importing = Some(cx.spawn(async move |this, cx| {
            let result = join(io.spawn(async move { account.library().await.map(|lib| (account, lib)) })).await;
            this.update(cx, |this, cx| {
                this.importing = None;
                match result {
                    Ok((account, library)) => {
                        let added = apply_account(&mut this.store, &profile, &library);
                        if account.mode == AccountMode::Import {
                            music::youtube::account::forget();
                        }
                        if announce {
                            Toasts::about(
                                Outcome::Done,
                                "toast-account-imported",
                                added.to_string(),
                                cx,
                            );
                        }
                    }
                    Err(error) => {
                        log::warn!("vault: account import failed: {error:#}");
                        if announce {
                            Toasts::about(
                                Outcome::Failed,
                                "toast-import-failed",
                                format!("{error:#}"),
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Imports Spotify songs as local library entries with portable track IDs.
    pub fn import_spotify(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if self.importing.is_some() || session.is_pending() {
            return;
        }
        let client = session
            .client()
            .filter(|_| session.provider_slug() == Some("spotify"));
        let profile = self.profile(cx);
        let io = self.io.clone();
        self.importing = Some(cx.spawn(async move |this, cx| {
            let result =
                join(io.spawn(async move { music::import_spotify_library(client).await })).await;
            this.update(cx, |this, cx| {
                this.importing = None;
                match result {
                    Ok((library, skipped)) => {
                        let added = apply_account(&mut this.store, &profile, &library);
                        Toasts::about(
                            Outcome::Done,
                            "toast-spotify-imported",
                            added.to_string(),
                            cx,
                        );
                        if skipped > 0 {
                            Toasts::about(
                                Outcome::Failed,
                                "toast-spotify-import-skipped",
                                skipped.to_string(),
                                cx,
                            );
                        }
                    }
                    Err(error) => {
                        log::warn!("vault: Spotify import failed: {error:#}");
                        Toasts::about(
                            Outcome::Failed,
                            "toast-import-failed",
                            format!("{error:#}"),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The YouTube playlist an own playlist was imported from, while the account is in Full
    /// mode: edits to it go to the account too.
    fn account_playlist(&mut self, profile: &str, id: &str) -> Option<String> {
        if account_mode() != Some(AccountMode::Full) {
            return None;
        }
        let source = self.store.playlist(profile, id)?.source_id?;
        source.strip_prefix("yt:").map(str::to_owned)
    }

    /// Sends a change made here to the account, in Full mode only. The only path, with
    /// `Library`'s likes, by which this app writes to Google.
    fn push(
        &self,
        cx: &gpui::App,
        work: impl FnOnce(
            Arc<dyn MusicApi>,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>,
        >,
    ) {
        if account_mode() != Some(AccountMode::Full)
            || self.session.read(cx).provider_slug() == Some("spotify")
        {
            return;
        }
        let Some(client) = self.client(cx) else {
            return;
        };
        let work = work(client);
        self.io.spawn(async move {
            if let Err(error) = work.await {
                log::warn!("vault: cannot update the YouTube account: {error:#}");
            }
        });
    }

    /// Imports a YouTube Music Takeout folder into the current profile (see `apply_takeout`).
    pub fn import_takeout(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if self.importing.is_some() {
            return;
        }
        let profile = self.profile(cx);
        let client = self.client(cx);
        let io = self.io.clone();
        self.importing = Some(cx.spawn(async move |this, cx| {
            let result = io
                .spawn(async move {
                    let takeout = music::takeout::read(&folder)?;
                    let known = resolve_takeout(client, &takeout).await;
                    Ok::<_, anyhow::Error>((takeout, known))
                })
                .await;
            this.update(cx, |this, cx| {
                this.importing = None;
                match result {
                    Ok(Ok((takeout, known))) => {
                        apply_takeout(&mut this.store, &profile, &takeout, &known);
                        let count = takeout.likes.len()
                            + takeout.playlists.iter().map(|p| p.ids.len()).sum::<usize>();
                        Toasts::about(
                            Outcome::Done,
                            "toast-takeout-imported",
                            count.to_string(),
                            cx,
                        );
                    }
                    Ok(Err(error)) => {
                        log::warn!("vault: takeout import failed: {error:#}");
                        Toasts::about(
                            Outcome::Failed,
                            "toast-import-failed",
                            format!("{error:#}"),
                            cx,
                        );
                    }
                    Err(error) => log::warn!("vault: takeout task failed: {error}"),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Moves the audio files under `source` into the music folder (see `music::import`) and
    /// puts them in the current profile's Library. The caller has already confirmed.
    pub fn import(&mut self, plan: ImportPlan, profile: String, cx: &mut Context<Self>) {
        if self.importing.is_some() {
            return;
        }
        let root = self.store.root().to_owned();
        let local = self.session.read(cx).local_provider();
        let io = self.io.clone();
        self.importing = Some(cx.spawn(async move |this, cx| {
            let result = io
                .spawn_blocking(move || {
                    let moved = plan.execute(&root)?;
                    Ok::<_, anyhow::Error>(
                        moved
                            .into_iter()
                            .map(|moved| {
                                let track =
                                    imported_track(&moved.to, local.track_from_path(&moved.to));
                                (track, moved.to, moved.removed_source)
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                this.importing = None;
                match result {
                    Ok(Ok(moved)) => {
                        let count = moved.len();
                        let mut remaining = 0;
                        for (track, path, removed_source) in moved {
                            remaining += usize::from(!removed_source);
                            this.store.hold(&profile, &track, IMPORTED);
                            if let Some(id) = track.id.as_deref() {
                                this.store.placed(id, &path);
                            }
                        }
                        if remaining == 0 {
                            Toasts::about(Outcome::Done, "toast-imported", count.to_string(), cx);
                        } else {
                            Toasts::about(
                                Outcome::Failed,
                                "toast-import-cleanup",
                                remaining.to_string(),
                                cx,
                            );
                        }
                    }
                    Ok(Err(error)) => {
                        log::warn!("vault: import failed: {error:#}");
                        Toasts::about(
                            Outcome::Failed,
                            "toast-import-failed",
                            format!("{error:#}"),
                            cx,
                        );
                    }
                    Err(error) => log::warn!("vault: import task failed: {error}"),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// How many downloaded files a move of the music folder would carry.
    pub fn placed_count(&self) -> usize {
        self.store.placed_paths().len()
    }

    /// Moves every downloaded file to `to`, then makes it the music folder. Refused while an
    /// import, a move or a download runs, since a file landing mid-move would be left behind.
    pub fn relocate(&mut self, to: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.importing.is_some() || self.downloads.read(cx).active() {
            Toasts::about(Outcome::Failed, "toast-relocate-busy", String::new(), cx);
            return;
        }
        let from = self.store.root().to_owned();
        if from == to {
            return;
        }
        self.moving_music = true;
        let files = self.store.placed_paths();
        let io = self.io.clone();
        let target = to.clone();
        self.importing = Some(cx.spawn(async move |this, cx| {
            let result = io
                .spawn_blocking(move || {
                    let target = target.canonicalize()?;
                    let moved = music::downloads::relocate_music_dir(&from, &target, &files)?;
                    Ok::<_, anyhow::Error>((target, moved))
                })
                .await;
            this.update(cx, |this, cx| {
                this.importing = None;
                this.moving_music = false;
                match result {
                    Ok(Ok((target, moved))) => {
                        this.store.set_root(target);
                        Toasts::about(Outcome::Done, "toast-relocated", moved.to_string(), cx);
                    }
                    Ok(Err(error)) => {
                        log::warn!("vault: moving the music folder failed: {error:#}");
                        Toasts::about(
                            Outcome::Failed,
                            "toast-relocate-failed",
                            format!("{error:#}"),
                            cx,
                        );
                    }
                    Err(error) => log::warn!("vault: move task failed: {error}"),
                }
                this.resume(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    // Internals.

    fn client(&self, cx: &gpui::App) -> Option<Arc<dyn MusicApi>> {
        self.session.read(cx).client()
    }

    fn fetch(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        self.fetch_requested(tracks, false, cx);
    }

    fn fetch_requested(&mut self, tracks: Vec<Track>, priority: bool, cx: &mut Context<Self>) {
        if tracks.is_empty() || self.moving_music {
            return;
        }
        self.downloads
            .update(cx, |downloads, cx| downloads.download(tracks, priority, cx));
    }

    /// Restarts the downloads a previous run left unfinished.
    fn resume(&mut self, cx: &mut Context<Self>) {
        let mut unfinished = self.store.unfinished();
        self.downloads.update(cx, |downloads, cx| {
            downloads.restore_failed(&unfinished, cx);
            unfinished.retain(|track| {
                track.id.as_deref().is_some_and(|id| !music::is_local_id(id) && downloads.can_resume(id))
            });
        });
        self.fetch(unfinished, cx);
    }

    /// Reads an album's songs and holds them for `reason`, numbered as the album numbers them.
    fn hold_album(
        &mut self,
        profile: String,
        album_id: String,
        reason: String,
        liked_key: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client(cx) else {
            return;
        };
        let io = self.io.clone();
        let task = cx.spawn(async move |this, cx| {
            let tracks = join(io.spawn(async move {
                let _slot = ALBUM_SLOTS.acquire().await?;
                client.album_tracks(&album_id).await
            }))
            .await;
            let Ok(tracks) =
                tracks.inspect_err(|error| log::warn!("vault: cannot read the album: {error:#}"))
            else {
                return;
            };
            this.update(cx, |this, cx| {
                if let Some(key) = liked_key
                    && !this.store.liked_collection(&profile, "album", &key)
                {
                    return;
                }
                this.store.defer();
                let wanted: Vec<Track> = tracks
                    .into_iter()
                    .filter(|track| this.store.hold(&profile, track, &reason))
                    .collect();
                this.store.flush();
                if reason == DOWNLOADED {
                    this.fetch(wanted, cx);
                }
                cx.notify();
            })
            .ok();
        });
        task.detach();
    }

    /// Reads remote playlist `remote` and adds what own copy `own` is missing. Only a download
    /// copy fetches the new files; a followed like stays virtual.
    fn refresh_copy(
        &mut self,
        profile: String,
        own: String,
        remote: String,
        download: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client(cx) else {
            return;
        };
        let io = self.io.clone();
        let task = cx.spawn(async move |this, cx| {
            let tracks = join(io.spawn(async move { client.playlist_tracks(&remote).await })).await;
            let Ok(tracks) = tracks
                .inspect_err(|error| log::warn!("vault: cannot read the playlist: {error:#}"))
            else {
                return;
            };
            this.update(cx, |this, cx| {
                let mut have: std::collections::HashSet<String> = this
                    .store
                    .playlist(&profile, &own)
                    .map(|playlist| playlist.items.into_iter().map(|item| item.id).collect())
                    .unwrap_or_default();
                let new: Vec<Track> = tracks
                    .into_iter()
                    .filter(|track| {
                        track.playable
                            && track.id.as_ref().is_some_and(|id| have.insert(id.clone()))
                    })
                    .collect();
                if !new.is_empty() {
                    log::info!("vault: {} new songs for playlist {own}", new.len());
                    this.add_for(
                        &profile,
                        &own,
                        &new.into_iter().map(single).collect::<Vec<_>>(),
                        download,
                        cx,
                    );
                }
            })
            .ok();
        });
        task.detach();
    }
}

/// Resolves a remote song to the local engine's source id while preserving the queue's id.
pub(crate) fn downloaded_source(id: &str, cx: &gpui::App) -> Option<String> {
    let path = cx
        .try_global::<crate::Sonora>()?
        .vault
        .read(cx)
        .file(id, cx)?;
    Some(format!("{}{}", music::LOCAL_TRACK_PREFIX, path.display()))
}

/// Whether `id` names one of the profile's own playlists rather than a YouTube one.
pub fn is_own_playlist(id: &str) -> bool {
    id.starts_with(OWN_PLAYLIST)
}

/// The Liked songs tile, which lists the likes and cannot be edited like a real playlist.
pub fn is_liked_playlist(id: &str) -> bool {
    id == store::LIKED_PLAYLIST
}

/// A song picked on its own, whose list position is not an album track number.
fn single(mut track: Track) -> Track {
    track.track_number = 0;
    track
}

fn ref_of(id: &str, title: &str, subtitle: &str, cover: Option<String>) -> DocRef {
    let (source, id) = match id.strip_prefix("soundcloud:album:") {
        Some(number) => ("sc", format!("album-{number}")),
        None => ("yt", id.to_owned()),
    };
    DocRef {
        source: source.to_owned(),
        id,
        title: title.chars().take(500).collect(),
        subtitle: (!subtitle.is_empty()).then(|| subtitle.chars().take(500).collect()),
        cover: cover.filter(|cover| cover.len() <= 2000),
    }
}

fn album_of(item: &DocRef) -> Album {
    Album {
        id: match (item.source.as_str(), item.id.strip_prefix("album-")) {
            ("sc", Some(number)) => format!("soundcloud:album:{number}"),
            _ => item.id.clone(),
        },
        name: item.title.clone(),
        artists: item.subtitle.clone().unwrap_or_default(),
        artist_refs: Vec::new(),
        cover: item.cover.clone(),
        cover_large: item.cover.clone(),
        release_type: ReleaseType::Album,
        year: 0,
        track_count: 0,
        release_date: String::new(),
        label: String::new(),
        copyrights: Vec::new(),
        added_at: None,
    }
}

/// An imported file's track: its tags, else its file name.
fn imported_track(path: &std::path::Path, tagged: Option<Track>) -> Track {
    tagged.unwrap_or_else(|| {
        let mut track = store::app_track(&doc::DocTrack {
            source: String::new(),
            id: String::new(),
            title: path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default(),
            artist: String::new(),
            album: None,
            duration: 0,
            cover: None,
        });
        track.id = Some(format!("{}{}", music::LOCAL_TRACK_PREFIX, path.display()));
        track
    })
}

/// `hikari-music --import <folder>`: the Settings import without the window, into the current
/// profile. Returns how many files moved and how many sources could not be removed.
pub fn import_folder(source: &std::path::Path) -> anyhow::Result<(usize, usize)> {
    let state = dirs::state_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music");
    let profile = crate::Profiles::load(state.clone()).current_id().to_owned();
    let mut store = Store::load(state.join("library"), music::downloads::music_dir());
    let cache = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music");
    let plan = ImportPlan::prepare(source)?;
    let moved = plan.execute(store.root())?;
    let mut remaining = 0;
    let count = moved.len();
    for moved in moved {
        remaining += usize::from(!moved.removed_source);
        let track = imported_track(&moved.to, music::local::track_from_path(&moved.to, &cache));
        store.hold(&profile, &track, IMPORTED);
        if let Some(id) = track.id.as_deref() {
            store.placed(id, &moved.to);
        }
    }
    Ok((count, remaining))
}

/// Looks up full details (cover, duration, album) of every song a Takeout likes or lists, six at
/// a time. Songs that fail keep the Takeout's own title and artist.
pub async fn resolve_takeout(
    client: Option<Arc<dyn MusicApi>>,
    takeout: &music::takeout::Takeout,
) -> std::collections::HashMap<String, Track> {
    use futures::StreamExt as _;
    let Some(client) = client else {
        return Default::default();
    };
    let mut ids: Vec<String> = takeout.likes.iter().map(|song| song.id.clone()).collect();
    ids.extend(takeout.playlists.iter().flat_map(|p| p.ids.iter().cloned()));
    ids.sort_unstable();
    ids.dedup();
    futures::stream::iter(ids)
        .map(|id| {
            let client = client.clone();
            async move { client.track(&id).await.ok().map(|track| (id, track)) }
        })
        .buffer_unordered(6)
        .filter_map(|found| async move { found })
        .collect()
        .await
}

/// Puts a Takeout into `profile`'s library: library songs become likes, playlists become own
/// playlists (an existing one with the same name is left alone), YouTube Music plays go into
/// history. Nothing is downloaded: the Library stays virtual.
pub fn apply_takeout(
    store: &mut Store,
    profile: &str,
    takeout: &music::takeout::Takeout,
    known: &std::collections::HashMap<String, Track>,
) {
    let track = |song: &music::takeout::Song| {
        known
            .get(&song.id)
            .cloned()
            .unwrap_or_else(|| takeout_track(song))
    };
    store.defer();
    for song in &takeout.likes {
        store.like_track(profile, &track(song));
    }
    let existing: Vec<String> = store
        .playlists(profile)
        .into_iter()
        .map(|(_, playlist)| playlist.name)
        .collect();
    for playlist in &takeout.playlists {
        if existing.contains(&playlist.title) {
            continue;
        }
        let tracks: Vec<Track> = playlist
            .ids
            .iter()
            .map(|id| {
                known.get(id).cloned().unwrap_or_else(|| {
                    takeout_track(&music::takeout::Song {
                        id: id.clone(),
                        title: id.clone(),
                        artist: String::new(),
                        album: String::new(),
                    })
                })
            })
            .collect();
        let id = store.create_playlist(profile, &playlist.title, None);
        store.add_to_playlist(profile, &id, &tracks);
    }
    let plays = takeout
        .plays
        .iter()
        .map(|play| {
            (
                format!("takeout-{}-{}", play.song.id, play.at),
                play.at,
                track(&play.song),
            )
        })
        .collect();
    store.add_plays(profile, plays);
    store.flush();
}

/// The connected account's mode, if one is connected.
pub fn account_mode() -> Option<AccountMode> {
    music::youtube::account::load().map(|account| account.mode)
}

/// Merges an account's library into `profile` without downloading, and returns how many
/// entries it added. Anything the profile already has, or had and removed, is left as it is,
/// so an import never duplicates a like or brings back one taken away here. A playlist merges
/// into the own playlist imported from it before, else into one with the same name, else
/// becomes a new own playlist, and only songs it lacks are added.
pub fn apply_account(
    store: &mut Store,
    profile: &str,
    library: &music::youtube::account::AccountLibrary,
) -> usize {
    store.defer();
    let mut added = 0;
    let doc = store.doc(profile).clone();
    // oldest first, so the account's newest like is the newest here too
    for track in library.likes.iter().rev() {
        if track.id.as_deref().is_some_and(|id| !doc.likes.songs.contains_key(&key_of(id))) {
            store.like_track(profile, track);
            added += 1;
        }
    }
    for album in &library.albums {
        let item = ref_of(&album.id, &album.name, &album.artists, album.cover.clone());
        if !doc.likes.albums.contains_key(&item.key()) {
            store.like_collection(profile, "album", item);
            added += 1;
        }
    }
    for artist in &library.artists {
        let item = ref_of(&artist.id, &artist.name, "", artist.cover.clone());
        if !doc.likes.artists.contains_key(&item.key()) {
            store.like_collection(profile, "artist", item);
            added += 1;
        }
    }
    for (playlist, tracks) in &library.playlists {
        let source = key_of(&playlist.id);
        let own = store.playlists(profile);
        let found = own
            .iter()
            .find(|(_, list)| list.source_id.as_deref() == Some(source.as_str()))
            .or_else(|| {
                own.iter()
                    .find(|(_, list)| list.name.trim().eq_ignore_ascii_case(playlist.name.trim()))
            });
        let (id, have) = match found {
            Some((id, list)) => (
                id.clone(),
                list.items.iter().map(doc::DocTrack::key).collect::<std::collections::HashSet<_>>(),
            ),
            None => (
                store.create_playlist(
                    profile,
                    &playlist.name,
                    (!source.starts_with("spotify:")).then_some(source),
                ),
                Default::default(),
            ),
        };
        let mut seen = have;
        let missing: Vec<Track> = tracks
            .iter()
            .filter(|track| {
                track
                    .id
                    .as_deref()
                    .is_some_and(|song| seen.insert(key_of(song)))
            })
            .cloned()
            .collect();
        added += missing.len();
        store.add_to_playlist(profile, &id, &missing);
    }
    store.flush();
    added
}

/// `hikari-music --import-takeout <folder>`: the Settings import without the window, into the
/// current profile. Run it while the window is closed; the Library is virtual, so nothing downloads.
pub async fn import_takeout_headless(
    folder: &std::path::Path,
    client: Option<Arc<dyn MusicApi>>,
) -> anyhow::Result<(usize, usize, usize)> {
    let takeout = music::takeout::read(folder)?;
    let known = resolve_takeout(client, &takeout).await;
    let state = dirs::state_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music");
    let profile = crate::Profiles::load(state.clone()).current_id().to_owned();
    let mut store = Store::load(state.join("library"), music::downloads::music_dir());
    apply_takeout(&mut store, &profile, &takeout, &known);
    Ok((
        takeout.likes.len(),
        takeout.playlists.len(),
        takeout.plays.len(),
    ))
}

fn takeout_track(song: &music::takeout::Song) -> Track {
    store::app_track(&doc::DocTrack {
        source: "yt".to_owned(),
        id: song.id.clone(),
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: (!song.album.is_empty()).then(|| song.album.clone()),
        duration: 0,
        cover: None,
    })
}

/// `hikari-music --like-playlist <link or id>`: likes every song of a public or unlisted
/// playlist in the current profile (the Library is virtual, nothing downloads). For bringing
/// over YouTube Music likes, which a signed-out app cannot read. Run it with the window closed.
pub async fn like_playlist_headless(
    playlist: &str,
    client: Arc<dyn MusicApi>,
) -> anyhow::Result<usize> {
    use anyhow::Context as _;
    let id = playlist
        .split(['?', '&'])
        .find_map(|part| part.strip_prefix("list="))
        .unwrap_or(playlist)
        .trim();
    let tracks = client
        .playlist_tracks(id)
        .await
        .with_context(|| format!("cannot read playlist {id}"))?;
    let state = dirs::state_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("hikari-music");
    let profile = crate::Profiles::load(state.clone()).current_id().to_owned();
    let mut store = Store::load(state.join("library"), music::downloads::music_dir());
    store.defer();
    // Oldest first, so the playlist's first song ends up the newest like.
    for track in tracks.iter().rev() {
        store.like_track(&profile, track);
    }
    store.flush();
    Ok(tracks.len())
}

/// Live likes, the newest like first, as YouTube Music and the phone list them. The map is keyed
/// by id, so without this the PC listed them in id order.
fn newest_first<T>(entries: &std::collections::BTreeMap<String, doc::Entry<T>>) -> Vec<(u64, &T)> {
    let mut live: Vec<(u64, &T)> = entries
        .values()
        .filter_map(|entry| match entry {
            doc::Entry::Live { at, item } => Some((*at, item)),
            doc::Entry::Gone(_) => None,
        })
        .collect();
    live.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    live
}

/// Document stamps are milliseconds, the app's `added_at` seconds.
fn seconds(at: u64) -> i64 {
    (at / 1000) as i64
}

#[cfg(test)]
mod newest_first_tests {
    use super::doc::{Entry, Tombstone};

    #[test]
    fn likes_list_newest_first_without_tombstones() {
        let entries = [("a", 5), ("b", 9), ("c", 1)]
            .into_iter()
            .map(|(id, at)| (id.to_owned(), Entry::Live { at, item: id }))
            .chain([(
                "d".to_owned(),
                Entry::Gone(Tombstone {
                    at: 20,
                    deleted: true,
                }),
            )])
            .collect();
        let order: Vec<_> = super::newest_first(&entries)
            .into_iter()
            .map(|(_, id)| *id)
            .collect();
        assert_eq!(order, ["b", "a", "c"]);
    }
}

#[cfg(test)]
mod account_import_tests {
    use super::store::{Store, tests::track};
    use music::youtube::account::AccountLibrary;

    fn playlist(id: &str, name: &str) -> music::Playlist {
        music::Playlist {
            id: id.to_owned(),
            name: name.to_owned(),
            owner: String::new(),
            owner_id: String::new(),
            owned: true,
            collaborative: false,
            blend: false,
            public: false,
            cover: None,
            track_count: 0,
            modified_at: None,
        }
    }

    #[test]
    fn merges_without_duplicates_or_resurrecting_removed_likes() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::load(dir.path().join("state"), dir.path().join("music"));
        let (a, b, c) = (
            track("aaaaaaaaaaa", "A"),
            track("bbbbbbbbbbb", "B"),
            track("ccccccccccc", "C"),
        );
        store.like_track("p", &a);
        store.like_track("p", &c);
        store.unlike_track("p", "ccccccccccc");
        let mine = store.create_playlist("p", "Road", None);
        store.add_to_playlist("p", &mine, &[a.clone()]);
        let library = AccountLibrary {
            likes: vec![b.clone(), a.clone(), c.clone()],
            playlists: vec![
                (
                    playlist("PLroad", "road"),
                    vec![a.clone(), b.clone(), b.clone()],
                ),
                (playlist("PLnew", "New"), vec![c.clone()]),
            ],
            ..AccountLibrary::default()
        };
        // b liked, b into Road, a new playlist with c
        assert_eq!(super::apply_account(&mut store, "p", &library), 3);
        let doc = store.doc("p").clone();
        assert!(doc.likes.songs["yt:bbbbbbbbbbb"].live().is_some());
        assert!(doc.likes.songs["yt:ccccccccccc"].live().is_none());
        let road = store.playlist("p", &mine).unwrap();
        assert_eq!(road.items.len(), 2);
        assert_eq!(store.playlists("p").len(), 2);
        // a second run adds nothing
        assert_eq!(super::apply_account(&mut store, "p", &library), 0);
    }
}
