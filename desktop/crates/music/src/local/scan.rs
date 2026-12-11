use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::progress;
use crate::{Album, ReleaseType, SavedArtist, Track};

use super::index::{Changes, Index, Remembered};
use super::wire::{self, Tagged};

const SEPARATORS: [char; 8] = ['-', '–', '—', '.', '_', '·', ':', ' '];

const MAX_READERS: usize = 8;

const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "m4a", "mp4", "aac", "ogg", "oga", "opus", "wav", "aiff", "aif", "aifc", "wv",
    "ape", "webm", "mka",
];

#[derive(Default)]
pub struct Scanned {
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<SavedArtist>,
    pub portraits: HashMap<String, String>,
}

pub(super) struct Found {
    pub path: PathBuf,
    pub mtime: i64,
    pub size: u64,
    pub known: bool,
}

pub(super) struct Folder {
    pub path: PathBuf,
    pub mtime: i64,
    pub known: bool,
}

pub(super) struct Reading {
    pub path: PathBuf,
    pub mtime: i64,
    pub size: u64,
    pub tagged: Tagged,
    pub fresh: bool,
}

pub(super) struct Look {
    pub path: PathBuf,
    pub mtime: i64,
    pub portrait: Option<String>,
    pub fresh: bool,
}

pub fn scan(roots: &[PathBuf], cache_dir: &Path, index: &Index) -> Scanned {
    let started = std::time::Instant::now();
    let progress = progress::start();
    let mut scanned = Scanned::default();
    let remembered = index.load();

    let mut files = Vec::new();
    let mut folders = Vec::new();
    let mut reached = Vec::new();
    for root in roots {
        if root.is_dir() {
            reached.push(root.clone());
            walk(root, &remembered, &mut files, &mut folders, &progress);
        }
    }
    let found = files.len();
    progress.found(found + folders.len());
    let walked = started.elapsed();
    if !progress.live() {
        return scanned;
    }

    let readings = read_tags(&files, &remembered, roots, cache_dir, &progress);
    let read = started.elapsed();
    if !progress.live() {
        return scanned;
    }

    let looks = look_for_portraits(&folders, &remembered, &readings, &progress);
    if !progress.live() {
        return scanned;
    }

    let changes = Changes::between(&remembered, &readings, &looks, &reached);
    let opened = readings.iter().filter(|reading| reading.fresh).count();
    scanned.portraits = name_portraits(&looks, &readings);
    let parsed: Vec<Tagged> = readings.into_iter().map(|reading| reading.tagged).collect();
    scanned.albums = group_albums(&parsed);
    scanned.artists = group_artists(&parsed, &scanned.portraits, &scanned.albums);
    scanned.tracks = parsed.into_iter().map(|tagged| tagged.track).collect();
    index.save(&changes);

    log::debug!(
        "local: scanned {found} files and {} folders in {}ms \
         ({}ms walking, {}ms reading {opened} changed tags, {}ms portraits), \
         {} tracks over {} albums",
        folders.len(),
        started.elapsed().as_millis(),
        walked.as_millis(),
        (read - walked).as_millis(),
        (started.elapsed() - read).as_millis(),
        scanned.tracks.len(),
        scanned.albums.len()
    );
    scanned
}

fn read_tags(
    files: &[Found],
    remembered: &Remembered,
    roots: &[PathBuf],
    cache_dir: &Path,
    progress: &progress::Scan,
) -> Vec<Reading> {
    spread(files, progress, |found| {
        let reading = match found.known {
            true => remembered.files.get(&found.path).map(|known| Reading {
                path: found.path.clone(),
                mtime: found.mtime,
                size: found.size,
                tagged: known.tagged.clone(),
                fresh: false,
            }),
            false => read_one(&found.path, roots, cache_dir).map(|tagged| Reading {
                path: found.path.clone(),
                mtime: found.mtime,
                size: found.size,
                tagged,
                fresh: true,
            }),
        };
        progress.read();
        reading
    })
}

fn read_one(path: &Path, roots: &[PathBuf], cache_dir: &Path) -> Option<Tagged> {
    let artist_hint = path
        .parent()
        .and_then(Path::parent)
        .filter(|dir| roots.iter().any(|root| dir.starts_with(root)))
        .map(folder_name);
    let (album_hint, _) = path
        .parent()
        .map(|dir| dated(&folder_name(dir)))
        .unwrap_or_default();
    let album_hint = (!album_hint.is_empty()).then_some(album_hint);

    wire::track_from_file(
        path,
        artist_hint.as_deref(),
        album_hint.as_deref(),
        cache_dir,
    )
}

fn spread<T, R>(
    items: &[T],
    progress: &progress::Scan,
    work: impl Fn(&T) -> Option<R> + Sync,
) -> Vec<R>
where
    T: Sync,
    R: Send,
{
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(MAX_READERS);
    let chunk = items.len().div_ceil(threads).max(1);

    std::thread::scope(|scope| {
        let workers: Vec<_> = items
            .chunks(chunk)
            .map(|chunk| {
                scope.spawn(|| {
                    chunk
                        .iter()
                        .take_while(|_| progress.live())
                        .filter_map(&work)
                        .collect::<Vec<_>>()
                })
            })
            .collect();

        workers
            .into_iter()
            .filter_map(|worker| worker.join().ok())
            .flatten()
            .collect()
    })
}

fn look_for_portraits(
    folders: &[Folder],
    remembered: &Remembered,
    readings: &[Reading],
    progress: &progress::Scan,
) -> Vec<Look> {
    let named: HashSet<String> = readings
        .iter()
        .flat_map(|reading| &reading.tagged.track.artist_refs)
        .map(|artist| wire::artist_id(&artist.name))
        .collect();

    spread(folders, progress, |folder| {
        let known = folder
            .known
            .then(|| remembered.folders.get(&folder.path))
            .flatten();
        let portrait = match known {
            Some(seen) => seen.portrait.clone(),
            None => named
                .contains(&wire::artist_id(&folder_name(&folder.path)))
                .then(|| wire::artist_cover(&folder.path))
                .flatten(),
        };
        progress.read();
        Some(Look {
            path: folder.path.clone(),
            mtime: folder.mtime,
            portrait,
            fresh: known.is_none(),
        })
    })
}

fn name_portraits(looks: &[Look], readings: &[Reading]) -> HashMap<String, String> {
    let artists: HashSet<String> = readings
        .iter()
        .flat_map(|reading| &reading.tagged.track.artist_refs)
        .map(|artist| wire::artist_id(&artist.name))
        .collect();

    let mut portraits = HashMap::new();
    for look in looks {
        let Some(portrait) = &look.portrait else {
            continue;
        };
        let artist = wire::artist_id(&folder_name(&look.path));
        if !artists.contains(&artist) {
            continue;
        }
        portraits
            .entry(artist.clone())
            .or_insert_with(|| portrait.clone());
    }
    portraits
}

fn group_albums(parsed: &[Tagged]) -> Vec<Album> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();

    for (index, tagged) in parsed.iter().enumerate() {
        let Some(id) = &tagged.track.album_id else {
            continue;
        };
        if !groups.contains_key(id) {
            order.push(id.clone());
        }
        groups.entry(id.clone()).or_default().push(index);
    }

    order
        .into_iter()
        .filter_map(|id| {
            let indices = groups.get(&id)?;
            let mut tracks: Vec<Track> = indices.iter().map(|&i| parsed[i].track.clone()).collect();
            tracks.sort_by_key(|track| (track.disc_number, track.track_number, track.name.clone()));

            let album_artists = indices
                .iter()
                .map(|&i| &parsed[i].album_artists)
                .find(|artists| !artists.is_empty())
                .cloned()
                .unwrap_or_else(|| wire::shared_artists(&tracks));
            let name = tracks[0].album.clone();
            let year = album_year(indices, parsed);
            let release = indices
                .iter()
                .find_map(|&i| parsed[i].release)
                .unwrap_or(ReleaseType::Album);

            Some(wire::album_from_tracks(
                &id,
                &name,
                &album_artists,
                &tracks,
                year,
                release,
            ))
        })
        .collect()
}

fn album_year(indices: &[usize], parsed: &[Tagged]) -> i32 {
    indices
        .iter()
        .find_map(|&i| parsed[i].year)
        .or_else(|| {
            parsed[indices[0]]
                .track
                .id
                .as_deref()
                .and_then(wire::path_from_track_id)
                .and_then(Path::parent)
                .and_then(|dir| dated(&folder_name(dir)).1)
        })
        .unwrap_or(0)
}

fn group_artists(
    parsed: &[Tagged],
    portraits: &HashMap<String, String>,
    albums: &[Album],
) -> Vec<SavedArtist> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();

    for (index, tagged) in parsed.iter().enumerate() {
        let track = &tagged.track;
        for artist_ref in &track.artist_refs {
            let id = artist_ref
                .id
                .clone()
                .unwrap_or_else(|| wire::artist_id(&artist_ref.name));
            if !groups.contains_key(&id) {
                order.push(id.clone());
            }
            groups.entry(id).or_default().push(index);
        }
    }

    order
        .into_iter()
        .filter_map(|id| {
            let indices = groups.get(&id)?;
            let name = indices.iter().find_map(|&i| {
                parsed[i].track.artist_refs.iter().find_map(|artist_ref| {
                    (artist_ref.id.as_deref() == Some(id.as_str())).then(|| artist_ref.name.clone())
                })
            })?;
            let cover = portraits
                .get(&id)
                .cloned()
                .or_else(|| {
                    albums
                        .iter()
                        .find(|album| {
                            album
                                .artist_refs
                                .iter()
                                .any(|album_ref| album_ref.id.as_deref() == Some(id.as_str()))
                        })
                        .and_then(|album| album.cover.clone())
                })
                .or_else(|| indices.iter().find_map(|&i| parsed[i].track.cover.clone()));
            Some(SavedArtist {
                id,
                name,
                cover,
                added_at: indices
                    .iter()
                    .filter_map(|&i| parsed[i].track.added_at)
                    .max(),
            })
        })
        .collect()
}

fn walk(
    dir: &Path,
    remembered: &Remembered,
    files: &mut Vec<Found>,
    folders: &mut Vec<Folder>,
    progress: &progress::Scan,
) {
    let Some((mtime, _)) = stat(dir) else {
        return;
    };
    let known = remembered.unchanged(dir, mtime);
    folders.push(Folder {
        path: dir.to_path_buf(),
        mtime,
        known,
    });

    match known {
        true => {
            let Some(children) = remembered.children(dir) else {
                return;
            };
            for path in &children.files {
                let found = match remembered.files.get(path) {
                    Some(known) => Found {
                        path: path.clone(),
                        mtime: known.mtime,
                        size: known.size,
                        known: true,
                    },
                    None => {
                        let Some((mtime, size)) = stat(path) else {
                            continue;
                        };
                        Found {
                            path: path.clone(),
                            mtime,
                            size,
                            known: false,
                        }
                    }
                };
                files.push(found);
            }
            for child in &children.folders {
                if !progress.live() {
                    return;
                }
                walk(child, remembered, files, folders, progress);
            }
        }
        false => {
            let Ok(read) = std::fs::read_dir(dir) else {
                return;
            };
            let mut here: Vec<(PathBuf, bool)> = read
                .filter_map(|entry| entry.ok())
                .map(|entry| {
                    let path = entry.path();
                    let folder = is_folder(&entry, &path);
                    (path, folder)
                })
                .collect();
            here.sort();
            for (path, folder) in here {
                if !progress.live() {
                    return;
                }
                if folder {
                    walk(&path, remembered, files, folders, progress);
                } else if is_audio_file(&path) {
                    let Some((mtime, size)) = stat(&path) else {
                        continue;
                    };
                    let known = remembered
                        .files
                        .get(&path)
                        .is_some_and(|known| known.mtime == mtime && known.size == size);
                    files.push(Found {
                        path,
                        mtime,
                        size,
                        known,
                    });
                }
            }
        }
    }
    progress.walking(files.len() + folders.len());
}

fn is_folder(entry: &std::fs::DirEntry, path: &Path) -> bool {
    match entry.file_type() {
        Ok(kind) if !kind.is_symlink() => kind.is_dir(),
        _ => path.is_dir(),
    }
}

fn stat(path: &Path) -> Option<(i64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let mtime = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    Some((mtime, metadata.len()))
}

fn dated(name: &str) -> (String, Option<i32>) {
    let name = name.trim();
    if let Some(dated) = leading_year(name) {
        return dated;
    }
    if let Some(dated) = trailing_year(name) {
        return dated;
    }
    if let Some(dated) = trailing_plain_year(name) {
        return dated;
    }

    (name.to_owned(), None)
}

fn plausible(year: i32) -> bool {
    (1000..=2999).contains(&year)
}

fn leading_year(name: &str) -> Option<(String, Option<i32>)> {
    let (open, rest) = match name.strip_prefix(['[', '(']) {
        Some(rest) => (true, rest),
        None => (false, name),
    };
    let (digits, rest) = rest
        .split_at_checked(4)
        .filter(|(_, rest)| !rest.starts_with(|letter: char| letter.is_ascii_digit()))?;
    let year = digits.parse::<i32>().ok().filter(|year| plausible(*year))?;
    let rest = match open {
        true => rest.strip_prefix([']', ')'])?,
        false => rest,
    };
    let rest = rest.trim_start_matches(SEPARATORS).trim();
    match rest.is_empty() {
        true => None,
        false => Some((rest.to_owned(), Some(year))),
    }
}

fn trailing_year(name: &str) -> Option<(String, Option<i32>)> {
    let rest = name.strip_suffix([']', ')'])?;
    let cut = rest.len().checked_sub(4)?;
    let (rest, digits) = rest.split_at_checked(cut)?;
    let year = digits.parse::<i32>().ok().filter(|year| plausible(*year))?;
    let rest = rest.strip_suffix(['[', '('])?.trim();
    match rest.is_empty() {
        true => None,
        false => Some((rest.to_owned(), Some(year))),
    }
}

fn trailing_plain_year(name: &str) -> Option<(String, Option<i32>)> {
    let cut = name.len().checked_sub(4)?;
    let (rest, digits) = name.split_at_checked(cut)?;
    let year = digits.parse::<i32>().ok().filter(|year| plausible(*year))?;
    let rest = rest.trim_end_matches(SEPARATORS).trim();
    match rest.is_empty() {
        true => None,
        false => Some((rest.to_owned(), Some(year))),
    }
}

fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.display().to_string())
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            AUDIO_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::{Mutex, MutexGuard};

    static SCANNING: Mutex<()> = Mutex::new(());

    fn alone() -> MutexGuard<'static, ()> {
        SCANNING.lock().unwrap_or_else(|held| held.into_inner())
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, []).unwrap();
    }

    fn scratch(name: &str) -> (PathBuf, Index) {
        let dir = std::env::temp_dir().join(name);
        let database = std::env::temp_dir().join(format!("{name}-index.sqlite"));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_file(&database);
        (dir, Index::new(storage::Cache::at(database)))
    }

    #[test]
    fn ignores_non_audio_files() {
        let _scanning = alone();
        let (dir, index) = scratch("sonora-scan-test-ignore");
        touch(&dir.join("notes.txt"));
        let scanned = scan(std::slice::from_ref(&dir), &dir, &index);
        assert!(scanned.tracks.is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn empty_root_yields_nothing() {
        let _scanning = alone();
        let (dir, index) = scratch("sonora-scan-test-missing");
        let scanned = scan(std::slice::from_ref(&dir), &dir, &index);
        assert!(scanned.tracks.is_empty());
        assert!(scanned.albums.is_empty());
    }

    #[test]
    fn a_folder_opening_with_a_year_gives_the_album_and_the_year() {
        assert_eq!(dated("1999 - Album"), ("Album".to_owned(), Some(1999)));
        assert_eq!(dated("[2004] Album"), ("Album".to_owned(), Some(2004)));
    }

    #[test]
    fn a_longer_number_opening_a_folder_is_not_a_year() {
        assert_eq!(dated("10000 Days"), ("10000 Days".to_owned(), None));
        assert_eq!(dated("20000 Leagues"), ("20000 Leagues".to_owned(), None));
    }

    #[test]
    fn walks_nested_folders_for_stray_audio_files() {
        let _scanning = alone();
        let (dir, _) = scratch("sonora-scan-test-stragglers");
        touch(&dir.join("top.mp3"));
        touch(&dir.join("a/b/c/deep.flac"));
        touch(&dir.join("a/b/c/notes.txt"));

        let mut found = Vec::new();
        let mut folders = Vec::new();
        walk(
            &dir,
            &Remembered::default(),
            &mut found,
            &mut folders,
            &crate::progress::start(),
        );

        let paths: Vec<PathBuf> = found.into_iter().map(|file| file.path).collect();
        assert_eq!(
            paths,
            vec![dir.join("a/b/c/deep.flac"), dir.join("top.mp3")]
        );
        let mut walked: Vec<PathBuf> = folders.into_iter().map(|folder| folder.path).collect();
        walked.sort();
        assert_eq!(
            walked,
            vec![
                dir.clone(),
                dir.join("a"),
                dir.join("a/b"),
                dir.join("a/b/c")
            ]
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_album_keeps_its_release_type_across_an_index_from_before_it() {
        let _scanning = alone();
        let name = "sonora-scan-test-release-type";
        let (dir, index) = scratch(name);
        let album = dir.join("Sylosis/The Path");
        fs::create_dir_all(&album).unwrap();
        for number in 1..=5 {
            let title = format!("TITLE=Track {number}");
            let track = format!("TRACKNUMBER={number}");
            let comments = [
                "ALBUM=The Path",
                "ALBUMARTIST=Sylosis",
                "RELEASETYPE=ep",
                title.as_str(),
                track.as_str(),
            ];
            super::super::tags::tests::flac(&album.join(format!("0{number}.flac")), &comments);
        }

        let first = scan(std::slice::from_ref(&dir), &dir, &index);
        assert_eq!(first.albums.len(), 1);
        assert_eq!(first.albums[0].release_type, ReleaseType::Ep);

        let database = std::env::temp_dir().join(format!("{name}-index.sqlite"));
        rusqlite::Connection::open(&database)
            .unwrap()
            .execute("UPDATE local_files SET track = '[null, null, null]'", [])
            .unwrap();
        let second = scan(std::slice::from_ref(&dir), &dir, &index);

        assert_eq!(second.tracks.len(), 5);
        assert_eq!(second.albums[0].release_type, ReleaseType::Ep);
        fs::remove_dir_all(&dir).ok();
    }
}
