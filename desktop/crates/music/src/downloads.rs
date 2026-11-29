//! Keeping streamed tracks under Hikari Music's music folder, using the
//! `Artist/Album/NN - Title.ext` layout and embedding tags and cover art.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context as _, Result};

/// A track's bytes fetched to keep, with the file extension they are stored under.
pub struct Download {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

/// Keeps import and download destination assignment from racing across file extensions.
pub(crate) static FILE_WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "flac", "ogg", "opus", "wav", "webm", "aac", "wma",
];

/// Other files using the same lyric sidecar name.
pub(crate) fn sidecar_in_use(path: &Path, extension: &str) -> bool {
    ["lrc", "LRC"]
        .into_iter()
        .chain(AUDIO_EXTENSIONS.iter().copied())
        .filter(|other| *other != extension)
        .any(|other| path.with_extension(other).symlink_metadata().is_ok())
}

/// The longest one file or folder name may be, in bytes. ext4 allows 255 and some
/// encrypted homes less; this leaves room for the extension and a track prefix.
const NAME_BUDGET: usize = 200;

/// The download folder: `~/Music/Hikari/`, or `HIKARI_MUSIC_MUSIC_DIR` when set (tests and
/// trial runs that must not touch the real folder).
pub fn music_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("HIKARI_MUSIC_MUSIC_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    dirs::audio_dir()
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("Music")
        })
        .join("Hikari")
}

/// Removes what a file name cannot hold and caps the length, falling back to `Unknown`.
fn sanitize(name: &str) -> String {
    let mut cleaned: String = name
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect();
    cleaned = cleaned.trim().trim_matches('.').trim().to_owned();
    let mut bytes = cleaned.as_bytes();
    while bytes.len() > NAME_BUDGET {
        let mut len = NAME_BUDGET.min(bytes.len());
        while len > 0 && !cleaned.is_char_boundary(len) {
            len -= 1;
        }
        if len == 0 {
            return "Unknown".to_owned();
        }
        bytes = &bytes[..len];
    }
    let trimmed = std::str::from_utf8(bytes).unwrap_or("Unknown");
    let trimmed = trimmed.trim().trim_matches('.').trim();
    match trimmed.is_empty() {
        true => "Unknown".to_owned(),
        false => trimmed.to_owned(),
    }
}

/// The `Artist/Album/NN - Title.ext` layout under `root`.
pub fn path_in(root: &std::path::Path, track: &crate::Track, extension: &str) -> PathBuf {
    let artist = track.artists.split(',').next().unwrap_or("").trim();
    let mut path = root.join(sanitize(artist));
    if !track.album.trim().is_empty() {
        path = path.join(sanitize(&track.album));
    }
    let title = sanitize(&track.name);
    let file = match track.track_number {
        0 => format!("{title}.{extension}"),
        number => format!("{number:02} - {title}.{extension}"),
    };
    path.join(file)
}

/// Requires ordinary subdirectories under the chosen music root.
pub fn check_parent(root: &Path, file: &Path) -> Result<()> {
    let relative = file
        .strip_prefix(root)
        .context("file is outside the music folder")?;
    let mut dir = root.to_owned();
    for component in relative.components() {
        anyhow::ensure!(
            matches!(component, Component::Normal(_)),
            "invalid music path"
        );
    }
    for component in relative
        .parent()
        .context("missing music folder")?
        .components()
    {
        dir.push(component);
        match dir.symlink_metadata() {
            Ok(metadata) => {
                anyhow::ensure!(metadata.is_dir(), "not a music folder: {}", dir.display())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Removes `from` and its parents while they are empty, stopping below `root`.
pub fn prune_empty(root: &std::path::Path, mut from: Option<&std::path::Path>) {
    while let Some(dir) = from {
        if dir == root || !dir.starts_with(root) || std::fs::remove_dir(dir).is_err() {
            break;
        }
        from = dir.parent();
    }
}

/// Fetches the cover art at `url`. Tiny responses are placeholders rather than art, the
/// way YouTube's 120x90 fallback is, so they are skipped.
pub async fn fetch_cover(url: &str) -> Option<Vec<u8>> {
    let body = reqwest::Client::new()
        .get(url)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .bytes()
        .await
        .ok()?;
    (body.len() > 5000).then(|| body.to_vec())
}

/// Writes and tags a new download. A different recording with the same filename gets its own
/// file. The vault handles reuse by track id.
pub fn store(track: &crate::Track, download: &Download, cover: Option<&[u8]>) -> Result<PathBuf> {
    store_in(&music_dir(), track, download, cover)
}

/// `store` under an explicit `root`. A WebM download is remuxed to Ogg Opus first; a remux
/// that fails keeps the WebM as served rather than losing the download.
pub fn store_in(
    root: &std::path::Path,
    track: &crate::Track,
    download: &Download,
    cover: Option<&[u8]>,
) -> Result<PathBuf> {
    let remuxed = match download.extension {
        "webm" => crate::remux::webm_to_ogg_opus(&download.bytes)
            .inspect_err(|error| log::warn!("downloads: keeping webm, remux failed: {error:#}"))
            .ok(),
        _ => None,
    };
    let (bytes, extension) = match &remuxed {
        Some(ogg) => (ogg.as_slice(), "opus"),
        None => (download.bytes.as_slice(), download.extension),
    };
    let final_path = path_in(root, track, extension);
    check_parent(root, &final_path)?;
    if let Some(parent) = final_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    let tmp = tempfile::NamedTempFile::new_in(final_path.parent().unwrap_or(root))
        .context("cannot stage the download")?;
    std::fs::write(tmp.path(), bytes).context("cannot write the download")?;
    tag(tmp.path(), track, cover);
    let _writes = FILE_WRITES
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let stem = final_path
        .file_stem()
        .context("missing download filename")?
        .to_string_lossy();
    let mut tmp = tmp;
    for number in 1.. {
        let candidate = if number == 1 {
            final_path.clone()
        } else {
            final_path.with_file_name(format!("{stem} ({number}).{extension}"))
        };
        // The stem is shared with its lyrics sidecar, even across audio formats.
        if sidecar_in_use(&candidate, extension) {
            continue;
        }
        match tmp.persist_noclobber(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                tmp = error.file;
            }
            Err(error) => {
                return Err(error).with_context(|| format!("cannot keep {}", candidate.display()));
            }
        }
    }
    unreachable!()
}

/// Writes `lyrics` as an `.lrc` file next to the audio file at `audio`: timed lines when the
/// lyrics are synced, the plain text otherwise.
pub fn write_lrc(audio: &std::path::Path, lyrics: &crate::Lyrics) -> Result<PathBuf> {
    let path = audio.with_extension("lrc");
    let text = match lyrics {
        crate::Lyrics::Plain { text, .. } => text.clone(),
        crate::Lyrics::Synced { lines } => lines
            .iter()
            .map(|line| {
                let centis = line.start.as_millis() / 10;
                format!(
                    "[{:02}:{:02}.{:02}]{}",
                    centis / 6000,
                    centis / 100 % 60,
                    centis % 100,
                    line.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
    };
    std::fs::write(&path, text + "\n")
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path)
}

/// Tags `path` from the library metadata and `cover`. A file lofty cannot describe keeps
/// its bytes untagged; only a warning is logged.
fn tag(path: &std::path::Path, track: &crate::Track, cover: Option<&[u8]>) {
    use lofty::config::WriteOptions;
    use lofty::file::{AudioFile as _, TaggedFileExt as _};
    use lofty::picture::{Picture, PictureType};
    use lofty::prelude::Accessor as _;
    use lofty::probe::Probe;
    use lofty::tag::Tag;

    let mut tagged = match Probe::open(path)
        .ok()
        .and_then(|probe| probe.guess_file_type().ok())
        .and_then(|probe| probe.read().ok())
    {
        Some(tagged) => tagged,
        None => {
            log::warn!("downloads: cannot read {} to tag it", path.display());
            return;
        }
    };
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tagged.primary_tag_type()));
    }
    let Some(tag) = tagged.primary_tag_mut() else {
        return;
    };
    tag.set_title(track.name.trim().to_owned());
    let artists: Vec<String> = track
        .artists
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    if !artists.is_empty() {
        tag.set_artist(artists.join(", "));
    }
    if !track.album.trim().is_empty() {
        tag.set_album(track.album.trim().to_owned());
    }
    if track.track_number > 0 {
        tag.set_track(track.track_number);
    }
    if let Some(cover) = cover
        && let Some(mime) = cover_mime(cover)
    {
        tag.push_picture(
            Picture::unchecked(cover.to_vec())
                .pic_type(PictureType::CoverFront)
                .mime_type(mime)
                .build(),
        );
    }
    if let Err(error) = tagged.save_to_path(path, WriteOptions::default()) {
        log::warn!("downloads: cannot tag {}: {error:#}", path.display());
    }
}

/// The image kind of `cover`, from its magic bytes. Anything else is not embedded.
fn cover_mime(cover: &[u8]) -> Option<lofty::picture::MimeType> {
    use lofty::picture::MimeType;
    if cover.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(MimeType::Jpeg)
    } else if cover.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(MimeType::Png)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_drops_what_a_file_name_cannot_hold() {
        assert_eq!(sanitize("a/b:c*d?e\"f<g>h|i\\j"), "abcdefghij");
        assert_eq!(sanitize(""), "Unknown");
        assert_eq!(sanitize("..."), "Unknown");
        assert_eq!(sanitize("  spaced  "), "spaced");
    }

    #[test]
    fn a_track_files_under_artist_album_and_number() {
        let track = crate::Track {
            id: Some("id".to_owned()),
            name: "Title".to_owned(),
            playable: true,
            artists: "Artist, Other".to_owned(),
            artist_refs: Vec::new(),
            album: "Album".to_owned(),
            album_id: None,
            cover: None,
            duration: std::time::Duration::ZERO,
            added_at: None,
            added_by: None,
            playcount: None,
            popularity: 0,
            explicit: false,
            track_number: 3,
            disc_number: 0,
            tags: Vec::new(),
            languages: Vec::new(),
            credits: Vec::new(),
        };
        let path = path_in(Path::new("Hikari"), &track, "m4a");
        assert!(path.ends_with("Hikari/Artist/Album/03 - Title.m4a"));
        let root = tempfile::tempdir().unwrap();
        let first = Download {
            bytes: b"first".to_vec(),
            extension: "m4a",
        };
        let second = Download {
            bytes: b"second".to_vec(),
            extension: "opus",
        };
        let first_path = store_in(root.path(), &track, &first, None).unwrap();
        let second_path = store_in(root.path(), &track, &second, None).unwrap();
        assert_ne!(
            first_path.with_extension("lrc"),
            second_path.with_extension("lrc")
        );
        assert_eq!(std::fs::read(first_path).unwrap(), b"first");
        assert_eq!(std::fs::read(second_path).unwrap(), b"second");
    }
}
