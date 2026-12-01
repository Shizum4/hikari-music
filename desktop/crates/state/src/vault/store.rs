//! The per-profile library and the device's file table, without gpui so it can be tested.
//!
//! Each profile has one protocol profile document (`library/<local id>.json`). The file table
//! (`library/files.json`) is device-local: one entry per song in a profile's Library, with the
//! full track, the file's path under the music root (absent while the song is only virtual), and
//! per profile the reasons it is held (`like`, `kept`, `dl`, `pl:<own playlist>`, `album:<key>`,
//! `playlist:<key>`, `import`). A song is in a profile's Library while that profile holds it for
//! any reason, downloaded or not; only `dl` and `import` put a file on disk.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use music::Track;
use serde::{Deserialize, Serialize};

use super::doc::{
    DocPlaylist, DocRef, DocTrack, Entry, HISTORY_LIMIT, Play, PlaylistEntry, ProfileDoc, Setting,
};

const FILES: &str = "files.json";
/// The settings key and values the protocol defines for what unliking does.
pub const UNLIKE_ACTION: &str = "unlikeAction";
/// The prefix of the profile's own playlists, so routes can tell them from YouTube's.
pub const OWN_PLAYLIST: &str = "hm-";
/// The Liked songs tile: an own-playlist id the store never generates (those are `hm-` + 12 hex).
pub const LIKED_PLAYLIST: &str = "hm-liked";

pub const LIKE: &str = "like";
pub const KEPT: &str = "kept";
pub const DOWNLOADED: &str = "dl";
pub const IMPORTED: &str = "import";
/// The app's SoundCloud track ids are `soundcloud:<number>`, the protocol's `sc:<number>`.
const SOUNDCLOUD: &str = "soundcloud:";

/// One song on disk, or on its way there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub track: Track,
    /// Relative to the music root. `None` while the download has not finished.
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub holders: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Files {
    entries: BTreeMap<String, FileEntry>,
}

pub struct Store {
    dir: PathBuf,
    root: PathBuf,
    docs: HashMap<String, ProfileDoc>,
    /// What this window last wrote per profile: a disk copy equal to it has no hub edits.
    written: HashMap<String, serde_json::Value>,
    files: Files,
    /// While set, saves are held back and done once by `flush` (a big import).
    deferred: Option<BTreeSet<String>>,
}

impl Store {
    /// Reads the file table under `dir`. Profile documents are read when first asked for.
    pub fn load(dir: PathBuf, root: PathBuf) -> Self {
        let files = std::fs::read_to_string(dir.join(FILES))
            .ok()
            .and_then(|text| {
                serde_json::from_str(&text)
                    .inspect_err(|error| log::warn!("vault: files.json unreadable: {error}"))
                    .ok()
            })
            .unwrap_or_default();
        Self {
            dir,
            root,
            docs: HashMap::new(),
            written: HashMap::new(),
            files,
            deferred: None,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Points the store at a new music root (after `music::downloads::relocate`).
    pub fn set_root(&mut self, root: PathBuf) {
        self.root = root;
    }

    /// Every finished download's path, relative to the root.
    pub fn placed_paths(&self) -> Vec<PathBuf> {
        self.files
            .entries
            .values()
            .filter_map(|entry| entry.path.clone())
            .collect()
    }

    /// The document of local profile `profile`, read or created on first use.
    pub fn doc(&mut self, profile: &str) -> &mut ProfileDoc {
        let path = self.dir.join(format!("{profile}.json"));
        self.docs.entry(profile.to_owned()).or_insert_with(|| {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| {
                    serde_json::from_str(&text)
                        .inspect_err(|error| {
                            log::warn!("vault: {} unreadable: {error}", path.display())
                        })
                        .ok()
                })
                .unwrap_or_else(|| ProfileDoc::new(profile, now()))
        })
    }

    /// The document of `profile` when it has been read already.
    pub fn peek(&self, profile: &str) -> Option<&ProfileDoc> {
        self.docs.get(profile)
    }

    /// Keeps the document's profile name in step with `profiles.json`.
    pub fn name_profile(&mut self, profile: &str, name: &str) {
        let doc = self.doc(profile);
        if doc.profile.name != name && !name.trim().is_empty() {
            doc.profile.name = name.chars().take(40).collect();
            doc.profile.at = now();
            self.save(profile);
        }
    }

    /// Whether unliking or removing keeps the song in the Library (`false` = delete, default).
    pub fn keeps_on_unlike(&mut self, profile: &str) -> bool {
        self.doc(profile)
            .settings
            .get(UNLIKE_ACTION)
            .is_some_and(|setting| setting.value == "keep")
    }

    pub fn set_keeps_on_unlike(&mut self, profile: &str, keep: bool) {
        let value = match keep {
            true => "keep",
            false => "delete",
        };
        self.doc(profile).settings.insert(
            UNLIKE_ACTION.to_owned(),
            Setting {
                at: now(),
                value: value.into(),
            },
        );
        self.save(profile);
    }

    // Likes.

    pub fn liked(&mut self, profile: &str, track_id: &str) -> bool {
        let key = key_of(track_id);
        self.doc(profile)
            .likes
            .songs
            .get(&key)
            .is_some_and(|entry| entry.live().is_some())
    }

    /// Likes `track` and puts it in the Library, without downloading it. Returns whether its
    /// file is still missing (the caller decides whether that matters).
    pub fn like_track(&mut self, profile: &str, track: &Track) -> bool {
        let Some(item) = doc_track(track) else {
            return false;
        };
        let key = item.key();
        let at = match self.doc(profile).likes.songs.get(&key) {
            Some(Entry::Live { at, .. }) => *at,
            _ => now(),
        };
        self.doc(profile)
            .likes
            .songs
            .insert(key, Entry::Live { at, item });
        self.hold(profile, track, LIKE)
    }

    /// Unlikes the song; returns the files that were deleted.
    pub fn unlike_track(&mut self, profile: &str, track_id: &str) -> Vec<PathBuf> {
        let key = key_of(track_id);
        self.doc(profile)
            .likes
            .songs
            .insert(key.clone(), Entry::tombstone(now()));
        self.let_go(profile, &key, LIKE)
    }

    /// Likes an album or remote playlist (`kind` is `album` or `playlist`). The caller holds its
    /// tracks with `hold(profile, track, &collection_reason(kind, key))`.
    pub fn like_collection(&mut self, profile: &str, kind: &str, item: DocRef) {
        let key = item.key();
        let likes = &mut self.doc(profile).likes;
        let map = match kind {
            "album" => &mut likes.albums,
            "artist" => &mut likes.artists,
            _ => &mut likes.playlists,
        };
        let at = match map.get(&key) {
            Some(Entry::Live { at, .. }) => *at,
            _ => now(),
        };
        map.insert(key, Entry::Live { at, item });
        self.save(profile);
    }

    pub fn unlike_collection(&mut self, profile: &str, kind: &str, key: &str) -> Vec<PathBuf> {
        let likes = &mut self.doc(profile).likes;
        let map = match kind {
            "album" => &mut likes.albums,
            "artist" => &mut likes.artists,
            _ => &mut likes.playlists,
        };
        map.insert(key.to_owned(), Entry::tombstone(now()));
        self.save(profile);
        let reason = collection_reason(kind, key);
        let keys = self.held_for(profile, &reason);
        keys.iter()
            .flat_map(|held| self.let_go(profile, held, &reason))
            .collect()
    }

    pub fn liked_collection(&mut self, profile: &str, kind: &str, key: &str) -> bool {
        let likes = &self.doc(profile).likes;
        let map = match kind {
            "album" => &likes.albums,
            "artist" => &likes.artists,
            _ => &likes.playlists,
        };
        map.get(key).is_some_and(|entry| entry.live().is_some())
    }

    // Own playlists.

    /// Creates a playlist and returns its id.
    pub fn create_playlist(&mut self, profile: &str, name: &str, source: Option<String>) -> String {
        let id = format!(
            "{OWN_PLAYLIST}{:012x}",
            fastrand::u64(..) & 0xffff_ffff_ffff
        );
        let name: String = name.trim().chars().take(200).collect();
        self.doc(profile).playlists.insert(
            id.clone(),
            PlaylistEntry::Live(DocPlaylist {
                at: now(),
                name: if name.is_empty() {
                    "Playlist".to_owned()
                } else {
                    name
                },
                items: Vec::new(),
                keep_in_sync: false,
                source_id: source,
            }),
        );
        self.save(profile);
        id
    }

    pub fn playlist(&mut self, profile: &str, id: &str) -> Option<DocPlaylist> {
        self.doc(profile).playlists.get(id)?.live().cloned()
    }

    /// The profile's live playlists, by id.
    pub fn playlists(&mut self, profile: &str) -> Vec<(String, DocPlaylist)> {
        self.doc(profile)
            .playlists
            .iter()
            .filter_map(|(id, entry)| Some((id.clone(), entry.live()?.clone())))
            .collect()
    }

    pub fn rename_playlist(&mut self, profile: &str, id: &str, name: &str) {
        self.edit_playlist(profile, id, |playlist| {
            playlist.name = name.trim().chars().take(200).collect()
        });
    }

    pub fn set_keep_in_sync(&mut self, profile: &str, id: &str, keep: bool) {
        self.edit_playlist(profile, id, |playlist| playlist.keep_in_sync = keep);
    }

    /// Adds `tracks` to a playlist and holds them. Returns the tracks still to download.
    pub fn add_to_playlist(&mut self, profile: &str, id: &str, tracks: &[Track]) -> Vec<Track> {
        let items: Vec<DocTrack> = tracks.iter().filter_map(doc_track).collect();
        if !self.edit_playlist(profile, id, |playlist| playlist.items.extend(items)) {
            return Vec::new();
        }
        let reason = own_reason(id);
        tracks
            .iter()
            .filter(|track| self.hold(profile, track, &reason))
            .cloned()
            .collect()
    }

    /// Removes the songs with `track_ids` from a playlist; returns the files deleted.
    pub fn remove_from_playlist(
        &mut self,
        profile: &str,
        id: &str,
        track_ids: &[String],
    ) -> Vec<PathBuf> {
        let ids: BTreeSet<&str> = track_ids.iter().map(String::as_str).collect();
        if !self.edit_playlist(profile, id, |playlist| {
            playlist
                .items
                .retain(|item| !ids.contains(item.id.as_str()))
        }) {
            return Vec::new();
        }
        let reason = own_reason(id);
        track_ids
            .iter()
            .flat_map(|track| self.let_go(profile, &key_of(track), &reason))
            .collect()
    }

    /// Moves the item at `from` to `to`.
    pub fn move_in_playlist(&mut self, profile: &str, id: &str, from: usize, to: usize) {
        self.edit_playlist(profile, id, |playlist| {
            if from < playlist.items.len() && to < playlist.items.len() {
                let item = playlist.items.remove(from);
                playlist.items.insert(to, item);
            }
        });
    }

    pub fn delete_playlist(&mut self, profile: &str, id: &str) -> Vec<PathBuf> {
        self.doc(profile).playlists.insert(
            id.to_owned(),
            PlaylistEntry::Gone(super::doc::Tombstone {
                at: now(),
                deleted: true,
            }),
        );
        self.save(profile);
        let reason = own_reason(id);
        let keys = self.held_for(profile, &reason);
        keys.iter()
            .flat_map(|held| self.let_go(profile, held, &reason))
            .collect()
    }

    fn edit_playlist(
        &mut self,
        profile: &str,
        id: &str,
        edit: impl FnOnce(&mut DocPlaylist),
    ) -> bool {
        let Some(playlist) = self
            .doc(profile)
            .playlists
            .get_mut(id)
            .and_then(PlaylistEntry::live_mut)
        else {
            return false;
        };
        edit(playlist);
        playlist.at = now();
        self.save(profile);
        true
    }

    // History.

    /// Records a play of `track`, newest first.
    pub fn played(&mut self, profile: &str, track: &Track) {
        let Some(item) = doc_track(track) else {
            return;
        };
        let history = &mut self.doc(profile).history;
        history.insert(
            0,
            Play {
                id: format!("{:016x}", fastrand::u64(..)),
                at: now(),
                track: item,
            },
        );
        history.truncate(HISTORY_LIMIT);
        self.save(profile);
    }

    /// Adds plays from elsewhere (an import). `id` makes a repeated import a no-op.
    pub fn add_plays(&mut self, profile: &str, plays: Vec<(String, u64, Track)>) {
        let history = &mut self.doc(profile).history;
        let known: BTreeSet<String> = history.iter().map(|play| play.id.clone()).collect();
        for (id, at, track) in plays {
            if let Some(item) = doc_track(&track)
                && !known.contains(&id)
            {
                history.push(Play {
                    id,
                    at,
                    track: item,
                });
            }
        }
        history.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.id.cmp(&a.id)));
        history.truncate(HISTORY_LIMIT);
        self.save(profile);
    }

    pub fn history(&mut self, profile: &str) -> Vec<Play> {
        self.doc(profile).history.clone()
    }

    // The file table.

    /// Holds `track` for `profile` for `reason`. Returns whether its file is missing: a file
    /// another profile already has is reused silently. Only `DOWNLOADED` records the song in the
    /// profile's `downloads` list, which is the explicit "keep a copy on disk" request.
    pub fn hold(&mut self, profile: &str, track: &Track, reason: &str) -> bool {
        let Some(id) = track.id.as_deref() else {
            return false;
        };
        let key = key_of(id);
        let entry = self
            .files
            .entries
            .entry(key.clone())
            .or_insert_with(|| FileEntry {
                track: track.clone(),
                path: None,
                holders: BTreeMap::new(),
            });
        entry
            .holders
            .entry(profile.to_owned())
            .or_default()
            .insert(reason.to_owned());
        let missing = entry.path.as_ref().is_none_or(|path| {
            let file = self.root.join(path);
            music::downloads::check_parent(&self.root, &file).is_err()
                || !file.symlink_metadata().is_ok_and(|info| info.is_file())
        });
        if reason == DOWNLOADED
            && let Some(item) = doc_track(track)
        {
            let downloads = &mut self.doc(profile).downloads;
            if downloads
                .get(&key)
                .is_none_or(|entry| entry.live().is_none())
            {
                downloads.insert(key, Entry::Live { at: now(), item });
            }
        }
        self.save(profile);
        missing
    }

    /// Records where a downloaded or imported song now lives.
    pub fn placed(&mut self, track_id: &str, path: &Path) {
        let key = key_of(track_id);
        let relative = path
            .strip_prefix(&self.root)
            .ok()
            .map(Path::to_owned)
            .or_else(|| {
                let root = self.root.canonicalize().ok()?;
                Some(path.strip_prefix(root).ok()?.to_owned())
            });
        let Some(relative) = relative else {
            return;
        };
        if let Some(entry) = self.files.entries.get_mut(&key) {
            entry.path = Some(relative);
            self.save_files();
        } else if !self
            .files
            .entries
            .values()
            .any(|entry| entry.path.as_ref() == Some(&relative))
        {
            // The last holder was removed while the download was still in flight.
            self.delete_file(&relative);
        }
    }

    /// Drops `reason` from what `profile` holds `key` for. With the profile's "Keep" setting a
    /// like, playlist or album reason turns into `kept` instead. Returns the files deleted.
    fn let_go(&mut self, profile: &str, key: &str, reason: &str) -> Vec<PathBuf> {
        let keep = self.keeps_on_unlike(profile);
        self.release(profile, key, reason, keep)
    }

    /// Drops `reason` for `profile`; the song leaves the profile's Library once no reason is
    /// left, and its file is deleted once no profile holds it and no other entry shares it.
    pub fn release(&mut self, profile: &str, key: &str, reason: &str, keep: bool) -> Vec<PathBuf> {
        let Some(entry) = self.files.entries.get_mut(key) else {
            self.save(profile);
            return Vec::new();
        };
        if let Some(reasons) = entry.holders.get_mut(profile) {
            if reasons.remove(reason) && keep {
                reasons.insert(KEPT.to_owned());
            }
            if reasons.is_empty() {
                entry.holders.remove(profile);
            }
        }
        let gone_for_profile = !entry.holders.contains_key(profile);
        let orphan = entry.holders.is_empty();
        let downloads = &mut self.doc(profile).downloads;
        if reason == DOWNLOADED
            && gone_for_profile
            && downloads
                .get(key)
                .is_some_and(|entry| entry.live().is_some())
        {
            downloads.insert(key.to_owned(), Entry::tombstone(now()));
        }
        let mut deleted = Vec::new();
        if orphan {
            let entry = self.files.entries.remove(key);
            if let Some(path) = entry.and_then(|entry| entry.path)
                && !self
                    .files
                    .entries
                    .values()
                    .any(|other| other.path.as_ref() == Some(&path))
            {
                deleted = self.delete_file(&path);
            }
        }
        self.save(profile);
        deleted
    }

    pub fn can_forget(&self, profile: &str, key: &str) -> bool {
        self.files
            .entries
            .get(key)
            .and_then(|entry| entry.holders.get(profile))
            .is_some_and(|reasons| {
                [LIKE, DOWNLOADED, KEPT, IMPORTED]
                    .iter()
                    .any(|reason| reasons.contains(*reason))
            })
    }

    /// Releases direct holds. A playlist or album still using this file keeps it.
    pub fn forget(&mut self, profile: &str, key: &str) -> Vec<PathBuf> {
        if self
            .files
            .entries
            .get(key)
            .and_then(|entry| entry.holders.get(profile))
            .is_some_and(|reasons| reasons.contains(LIKE))
        {
            self.doc(profile)
                .likes
                .songs
                .insert(key.to_owned(), Entry::tombstone(now()));
        }
        [LIKE, DOWNLOADED, KEPT, IMPORTED]
            .into_iter()
            .flat_map(|reason| self.release(profile, key, reason, false))
            .collect()
    }

    /// The keys `profile` holds for `reason`.
    pub fn held_for(&self, profile: &str, reason: &str) -> Vec<String> {
        self.files
            .entries
            .iter()
            .filter(|(_, entry)| {
                entry
                    .holders
                    .get(profile)
                    .is_some_and(|reasons| reasons.contains(reason))
            })
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Everything in `profile`'s Library, newest table order.
    pub fn library(&self, profile: &str) -> Vec<&FileEntry> {
        self.files
            .entries
            .values()
            .filter(|entry| entry.holders.contains_key(profile))
            .collect()
    }

    /// Songs a profile explicitly asked to keep on disk whose file is not there yet, to resume
    /// after a restart. Virtual Library entries (likes, playlists) are never resumed.
    pub fn unfinished(&self) -> Vec<Track> {
        self.files
            .entries
            .values()
            .filter(|entry| {
                self.absolute(entry).is_none()
                    && entry
                        .holders
                        .values()
                        .any(|reasons| reasons.contains(DOWNLOADED) || reasons.contains(IMPORTED))
            })
            .map(|entry| entry.track.clone())
            .collect()
    }

    pub fn entry(&self, track_id: &str) -> Option<&FileEntry> {
        self.files.entries.get(&key_of(track_id))
    }

    pub fn absolute(&self, entry: &FileEntry) -> Option<PathBuf> {
        let path = self.root.join(entry.path.as_ref()?);
        music::downloads::check_parent(&self.root, &path).ok()?;
        path.symlink_metadata().ok()?.is_file().then_some(path)
    }

    /// Deletes a file under the root, its `.lrc`, and the folders that leaves empty.
    fn delete_file(&self, relative: &Path) -> Vec<PathBuf> {
        let path = self.root.join(relative);
        if music::downloads::check_parent(&self.root, &path).is_err() || relative.is_absolute() {
            log::warn!(
                "vault: refusing to delete {} outside the music root",
                path.display()
            );
            return Vec::new();
        }
        let mut deleted = Vec::new();
        for file in [path.clone(), path.with_extension("lrc")] {
            match std::fs::remove_file(&file) {
                Ok(()) => deleted.push(file),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => log::warn!("vault: cannot delete {}: {error}", file.display()),
            }
        }
        music::downloads::prune_empty(&self.root, path.parent());
        deleted
    }

    /// Holds saves back until `flush`, so a bulk change writes each file once.
    pub fn defer(&mut self) {
        self.deferred.get_or_insert_default();
    }

    /// Writes what `defer` held back.
    pub fn flush(&mut self) {
        for profile in self.deferred.take().unwrap_or_default() {
            self.save(&profile);
        }
    }

    fn save(&mut self, profile: &str) {
        if let Some(pending) = &mut self.deferred {
            pending.insert(profile.to_owned());
            return;
        }
        if let Err(error) = self.merge_disk(profile) {
            log::warn!("vault: cannot save profile {profile}: {error}");
        }
        self.save_files();
    }

    /// Merges the in-memory document with the one on disk, which the hub (`--hub`) may have
    /// changed, under the hub's lock, and writes the result. Returns whether memory changed.
    fn merge_disk(&mut self, profile: &str) -> anyhow::Result<bool> {
        let Some(doc) = self.docs.get(profile) else {
            return Ok(false);
        };
        let mine = serde_json::to_value(doc)?;
        let tx = profile_vault::Transaction::open(&self.dir)?;
        // Typed read first, so a damaged file is overwritten instead of merged.
        let disk = tx
            .read::<ProfileDoc>(profile)
            .inspect_err(|error| log::warn!("vault: {profile}.json unreadable: {error}"))
            .ok()
            .flatten()
            .filter(|disk| disk.profile.id == doc.profile.id)
            .map(serde_json::to_value)
            .transpose()?;
        let merged = match &disk {
            Some(disk) if self.written.get(profile) != Some(disk) => {
                profile_vault::merge(disk, &mine)
            }
            _ => mine.clone(),
        };
        if disk.as_ref() != Some(&merged) {
            tx.write(profile, &merged)?;
        }
        self.written.insert(profile.to_owned(), merged.clone());
        let changed = merged != mine;
        if changed {
            self.docs
                .insert(profile.to_owned(), serde_json::from_value(merged)?);
        }
        Ok(changed)
    }

    /// Picks up what other devices changed through the hub, then makes the file table follow
    /// the document. Library entries are virtual: this never downloads a file.
    pub fn refresh(&mut self, profile: &str) -> bool {
        self.doc(profile);
        let merged = self.merge_disk(profile).unwrap_or_else(|error| {
            log::warn!("vault: cannot refresh profile {profile}: {error}");
            false
        });
        let released = self.reconcile(profile);
        merged || released
    }

    fn reconcile(&mut self, profile: &str) -> bool {
        let doc = self.doc(profile).clone();
        let held = |files: &Files, key: &str| -> BTreeSet<String> {
            files
                .entries
                .get(key)
                .and_then(|entry| entry.holders.get(profile))
                .cloned()
                .unwrap_or_default()
        };
        let mut wanted: Vec<(DocTrack, String)> = Vec::new();
        for item in doc.likes.songs.values().filter_map(Entry::live) {
            wanted.push((item.clone(), LIKE.to_owned()));
        }
        for (id, playlist) in &doc.playlists {
            for item in playlist.live().into_iter().flat_map(|p| &p.items) {
                wanted.push((item.clone(), own_reason(id)));
            }
        }
        for (item, reason) in wanted {
            if !held(&self.files, &item.key()).contains(&reason) {
                self.hold(profile, &app_track(&item), &reason);
            }
        }
        // Undo holds whose like or playlist item was removed on another device. Downloads are
        // per device, so a download another device removed never deletes a local file.
        let mut releases = Vec::new();
        for (key, entry) in &self.files.entries {
            for reason in entry.holders.get(profile).into_iter().flatten() {
                let gone = if reason == LIKE {
                    matches!(doc.likes.songs.get(key), Some(Entry::Gone(_)))
                } else if let Some(id) = reason.strip_prefix("pl:") {
                    doc.playlists.get(id).is_some_and(|playlist| {
                        playlist
                            .live()
                            .is_none_or(|p| !p.items.iter().any(|item| &item.key() == key))
                    })
                } else {
                    false
                };
                if gone {
                    releases.push((key.clone(), reason.clone()));
                }
            }
        }
        let released = !releases.is_empty();
        for (key, reason) in releases {
            self.let_go(profile, &key, &reason);
        }
        released
    }

    fn save_files(&self) {
        write_json(&self.dir.join(FILES), &self.files);
    }
}

/// The table key of a track id: `yt:<id>` for YouTube, the id itself for local files.
pub fn key_of(track_id: &str) -> String {
    if let Some(number) = track_id.strip_prefix("soundcloud:album:") {
        return format!("sc:album-{number}");
    }
    if let Some(number) = track_id.strip_prefix(SOUNDCLOUD) {
        return format!("sc:{number}");
    }
    match music::is_local_id(track_id) || track_id.contains(':') {
        true => track_id.to_owned(),
        false => format!("yt:{track_id}"),
    }
}

/// The reason an album or remote playlist like holds its songs for.
pub fn collection_reason(kind: &str, key: &str) -> String {
    format!("{kind}:{key}")
}

/// The reason an own playlist holds its songs for.
pub fn own_reason(id: &str) -> String {
    format!("pl:{id}")
}

/// The protocol track for a YouTube track; local files have none.
pub fn doc_track(track: &Track) -> Option<DocTrack> {
    let id = track.id.as_deref()?;
    let (source, id) = match id.strip_prefix(SOUNDCLOUD) {
        Some(number) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => {
            ("sc", number)
        }
        None if !music::is_local_id(id) && id.len() == 11 => ("yt", id),
        _ => return None,
    };
    Some(DocTrack {
        source: source.to_owned(),
        id: id.to_owned(),
        title: track.name.chars().take(500).collect(),
        artist: track.artists.chars().take(500).collect(),
        album: (!track.album.is_empty()).then(|| track.album.chars().take(500).collect()),
        duration: track.duration.as_secs(),
        cover: track.cover.clone().filter(|cover| cover.len() <= 2000),
    })
}

/// The app's track for a protocol track.
pub fn app_track(item: &DocTrack) -> Track {
    let id = match item.source.as_str() {
        "sc" => format!("{SOUNDCLOUD}{}", item.id),
        _ => item.id.clone(),
    };
    Track {
        id: Some(id),
        name: item.title.clone(),
        playable: true,
        artists: item.artist.clone(),
        artist_refs: Vec::new(),
        album: item.album.clone().unwrap_or_default(),
        album_id: None,
        cover: item.cover.clone(),
        duration: std::time::Duration::from_secs(item.duration),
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

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Writes through a temp file and a rename, so a crash never leaves half a file.
fn write_json<T: Serialize>(path: &Path, value: &T) {
    let write = || -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(temp, path)
    };
    if let Err(error) = write() {
        log::warn!("vault: cannot save {}: {error}", path.display());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn liked_tile_id_is_own_but_never_generated() {
        let (_dir, mut store) = fixture();
        let made = store.create_playlist("a", "Mix", None);
        assert!(made.starts_with(OWN_PLAYLIST) && LIKED_PLAYLIST.starts_with(OWN_PLAYLIST));
        // generated ids are hex after the prefix, and "liked" is not hex
        assert!(made[OWN_PLAYLIST.len()..].chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!LIKED_PLAYLIST[OWN_PLAYLIST.len()..].chars().all(|c| c.is_ascii_hexdigit()));
    }

    pub(crate) fn track(id: &str, title: &str) -> Track {
        let mut track = app_track(&DocTrack {
            source: "yt".to_owned(),
            id: id.to_owned(),
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            album: Some("Album".to_owned()),
            duration: 200,
            cover: None,
        });
        track.track_number = 0;
        track
    }

    /// Stands in for a finished download: writes the file and records it.
    fn download(store: &mut Store, track: &Track) -> PathBuf {
        let path = music::downloads::path_in(store.root(), track, "opus");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"audio").unwrap();
        std::fs::write(path.with_extension("lrc"), b"[00:01.00]la").unwrap();
        store.placed(track.id.as_deref().unwrap(), &path);
        path
    }

    fn fixture() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(dir.path().join("state"), dir.path().join("music"));
        (dir, store)
    }

    #[test]
    fn like_lists_a_virtual_song_and_unlike_removes_it() {
        let (_dir, mut store) = fixture();
        let song = track("dQw4w9WgXcQ", "Song");
        assert!(store.like_track("a", &song), "no file yet");
        assert_eq!(
            store.library("a").len(),
            1,
            "a like is in the Library without a file"
        );
        assert!(
            store
                .doc("a")
                .downloads
                .get("yt:dQw4w9WgXcQ")
                .is_none_or(|entry| entry.live().is_none()),
            "a like is not a download request"
        );

        assert!(store.unlike_track("a", "dQw4w9WgXcQ").is_empty());
        assert!(store.library("a").is_empty());
        assert!(
            store.doc("a").likes.songs["yt:dQw4w9WgXcQ"]
                .live()
                .is_none()
        );
    }

    #[test]
    fn a_download_survives_unlike_until_it_is_forgotten() {
        let (_dir, mut store) = fixture();
        let song = track("dQw4w9WgXcQ", "Song");
        store.like_track("a", &song);
        assert!(store.hold("a", &song, DOWNLOADED));
        let path = download(&mut store, &song);
        assert_eq!(store.library("a").len(), 1);
        assert!(
            store.doc("a").downloads["yt:dQw4w9WgXcQ"]
                .live()
                .is_some()
        );

        assert!(
            store.unlike_track("a", "dQw4w9WgXcQ").is_empty(),
            "the like no longer owns the file"
        );
        assert!(path.exists(), "the download is separate from the like");
        assert_eq!(store.library("a").len(), 1, "the download still holds it");
        assert!(
            store.doc("a").likes.songs["yt:dQw4w9WgXcQ"]
                .live()
                .is_none()
        );

        assert_eq!(store.forget("a", "yt:dQw4w9WgXcQ").len(), 2);
        assert!(!path.exists());
        assert!(store.library("a").is_empty());
    }

    #[test]
    fn two_profiles_share_one_file() {
        let (_dir, mut store) = fixture();
        let song = track("dQw4w9WgXcQ", "Song");
        assert!(store.hold("a", &song, DOWNLOADED));
        let path = download(&mut store, &song);
        assert!(
            !store.hold("b", &song, DOWNLOADED),
            "b reuses a's file without a download"
        );
        assert!(store.forget("a", "yt:dQw4w9WgXcQ").is_empty());
        assert!(path.exists(), "b still holds it");
        assert_eq!(store.library("b").len(), 1);
        assert!(store.library("a").is_empty());
        assert_eq!(store.forget("b", "yt:dQw4w9WgXcQ").len(), 2);
        assert!(!path.exists());
    }

    #[test]
    fn keep_setting_keeps_unliked_songs() {
        let (_dir, mut store) = fixture();
        let song = track("dQw4w9WgXcQ", "Song");
        store.set_keeps_on_unlike("a", true);
        store.like_track("a", &song);
        assert!(store.unlike_track("a", "dQw4w9WgXcQ").is_empty());
        assert_eq!(store.held_for("a", KEPT), vec!["yt:dQw4w9WgXcQ".to_owned()]);
        assert_eq!(store.forget("a", "yt:dQw4w9WgXcQ").len(), 0);
        assert!(store.library("a").is_empty());
    }

    #[test]
    fn an_in_flight_download_is_removed_if_the_last_hold_was_released() {
        let (_dir, mut store) = fixture();
        let song = track("dQw4w9WgXcQ", "Song");
        assert!(store.hold("a", &song, DOWNLOADED));
        assert!(store.forget("a", "yt:dQw4w9WgXcQ").is_empty());
        let path = store.root().join("song.opus");
        std::fs::create_dir_all(store.root()).unwrap();
        std::fs::write(&path, b"audio").unwrap();
        store.placed("dQw4w9WgXcQ", &path);
        assert!(!path.exists());
        assert!(store.library("a").is_empty());
    }

    #[test]
    fn a_liked_song_survives_its_playlist_removal() {
        let (_dir, mut store) = fixture();
        let song = track("dQw4w9WgXcQ", "Song");
        let id = store.create_playlist("a", "Mix", None);
        store.add_to_playlist("a", &id, &[song.clone()]);
        store.like_track("a", &song);
        assert!(
            store
                .remove_from_playlist("a", &id, &["dQw4w9WgXcQ".to_owned()])
                .is_empty()
        );
        assert!(store.liked("a", "dQw4w9WgXcQ"));
        assert_eq!(store.library("a").len(), 1);
        assert!(store.playlist("a", &id).unwrap().items.is_empty());
    }

    #[test]
    fn playlists_rename_reorder_and_delete() {
        let (_dir, mut store) = fixture();
        let id = store.create_playlist("a", "Mix", None);
        let songs = [track("aaaaaaaaaaa", "A"), track("bbbbbbbbbbb", "B")];
        store.add_to_playlist("a", &id, &songs);
        store.rename_playlist("a", &id, "Night");
        store.move_in_playlist("a", &id, 1, 0);
        let playlist = store.playlist("a", &id).unwrap();
        assert_eq!(playlist.name, "Night");
        assert_eq!(playlist.items[0].id, "bbbbbbbbbbb");
        store.delete_playlist("a", &id);
        assert!(store.playlist("a", &id).is_none());
        assert!(store.library("a").is_empty());
    }

    #[test]
    fn album_like_holds_and_unlike_releases_its_songs() {
        let (_dir, mut store) = fixture();
        let album = DocRef {
            source: "yt".to_owned(),
            id: "MPREb_abc".to_owned(),
            title: "Album".to_owned(),
            subtitle: None,
            cover: None,
        };
        store.like_collection("a", "album", album);
        let reason = collection_reason("album", "yt:MPREb_abc");
        let songs = [track("aaaaaaaaaaa", "A"), track("bbbbbbbbbbb", "B")];
        for song in &songs {
            store.hold("a", song, &reason);
        }
        assert_eq!(store.library("a").len(), 2);
        assert!(
            store
                .unlike_collection("a", "album", "yt:MPREb_abc")
                .is_empty(),
            "virtual songs have no files to delete"
        );
        assert!(store.library("a").is_empty());
    }

    /// What the store writes is still a valid protocol document and survives a reload.
    #[test]
    fn saved_documents_reload() {
        let (dir, mut store) = fixture();
        let song = track("dQw4w9WgXcQ", "Song");
        store.like_track("a", &song);
        store.played("a", &song);
        let id = store.doc("a").profile.id.clone();
        let mut again = Store::load(dir.path().join("state"), dir.path().join("music"));
        assert_eq!(again.doc("a").profile.id, id);
        assert_eq!(again.history("a").len(), 1);
        assert_eq!(again.library("a").len(), 1);
    }

    #[test]
    fn hub_edits_on_disk_are_merged_and_followed() {
        let (dir, mut store) = fixture();
        store.like_track("a", &track("aaaaaaaaaaa", "Mine"));
        // The hub merges a phone like into the file on disk.
        let file = dir.path().join("state/a.json");
        let mut disk: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let phone = doc_track(&track("bbbbbbbbbbb", "Phone")).unwrap();
        disk["likes"]["songs"]["yt:bbbbbbbbbbb"] =
            serde_json::json!({"at": now() + 10, "item": phone});
        std::fs::write(&file, serde_json::to_vec(&disk).unwrap()).unwrap();

        let changed = store.refresh("a");
        assert!(changed);
        assert!(store.liked("a", "aaaaaaaaaaa"), "the local like survives");
        assert!(store.liked("a", "bbbbbbbbbbb"), "the phone like arrives");
        assert_eq!(store.held_for("a", LIKE).len(), 2);
        assert!(!store.refresh("a"), "a second refresh is quiet");

        // The phone unlikes it later.
        let mut disk: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        disk["likes"]["songs"]["yt:bbbbbbbbbbb"] =
            serde_json::json!({"at": now() + 20, "deleted": true});
        std::fs::write(&file, serde_json::to_vec(&disk).unwrap()).unwrap();
        assert!(store.refresh("a"));
        assert_eq!(store.held_for("a", LIKE), vec!["yt:aaaaaaaaaaa".to_owned()]);
    }

    #[test]
    fn soundcloud_songs_map_to_sc_keys_and_back() {
        let song = track("soundcloud:1234567890", "Cloud");
        let item = doc_track(&song).expect("SoundCloud songs are synced");
        assert_eq!(
            (item.source.as_str(), item.id.as_str()),
            ("sc", "1234567890")
        );
        assert_eq!(item.key(), key_of("soundcloud:1234567890"));
        assert_eq!(
            app_track(&item).id.as_deref(),
            Some("soundcloud:1234567890")
        );
        assert!(music::soundcloud::is_track_id(
            app_track(&item).id.as_deref().unwrap()
        ));
        let (_dir, mut store) = fixture();
        assert!(store.like_track("a", &song), "no file yet, it is virtual");
        assert!(store.liked("a", "soundcloud:1234567890"));
    }
}
