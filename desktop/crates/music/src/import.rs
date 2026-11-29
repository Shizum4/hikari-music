//! Importing a folder of the user's own files: a real move into the music root's
//! `Artist/Album/NN - Title.ext` layout, done so that nothing can be lost.
//!
//! Every file is copied first, then every copy is read back from disk and checked against its
//! source (size and SHA-256). Only when all of them match are the sources deleted, one file at a
//! time, and the folders that leaves empty removed. Any failure before that removes the copies
//! this run made and leaves the source folder exactly as it was. Nothing else in the source
//! (covers, cue sheets, text) is deleted.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use sha2::{Digest as _, Sha256};

/// The audio files an import picks up.
const AUDIO: &[&str] = &["mp3", "m4a", "flac", "ogg", "opus", "wav", "webm", "aac", "wma"];

/// One file that was moved.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// The audio files under `source`, sorted, for the confirm dialog's count and the import.
pub fn scan(source: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut stack = vec![source.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| AUDIO.contains(&ext.to_ascii_lowercase().as_str()))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Moves the audio files under `source` into `root`, verified, as the module says.
pub fn import(source: &Path, root: &Path) -> Result<Vec<Moved>> {
    run(source, root, &|_| {})
}

/// `import`, with a hook run on each copy before verification so tests can damage one.
fn run(source: &Path, root: &Path, after_copy: &dyn Fn(&Path)) -> Result<Vec<Moved>> {
    std::fs::create_dir_all(root).with_context(|| format!("cannot create {}", root.display()))?;
    let source = source
        .canonicalize()
        .with_context(|| format!("cannot open {}", source.display()))?;
    let root = root.canonicalize().context("cannot open the music folder")?;
    if source.starts_with(&root) || root.starts_with(&source) {
        bail!("the folder overlaps the music folder, nothing was moved");
    }
    let files = scan(&source)?;
    if files.is_empty() {
        bail!("no audio files in {}", source.display());
    }

    // Copy. `made` lists the copies this run created, so a failure can take them back.
    let mut planned = Vec::new();
    let mut made: Vec<PathBuf> = Vec::new();
    let undo = |made: &[PathBuf]| {
        for copy in made {
            std::fs::remove_file(copy).ok();
            crate::downloads::prune_empty(&root, copy.parent());
        }
    };
    for from in &files {
        let hash = match hash(from) {
            Ok(hash) => hash,
            Err(error) => {
                undo(&made);
                return Err(error);
            }
        };
        let to = match destination(&root, from, &hash) {
            Ok(to) => to,
            Err(error) => {
                undo(&made);
                return Err(error);
            }
        };
        if !to.exists() {
            let copied = to
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::copy(from, &to));
            if let Err(error) = copied {
                undo(&made);
                return Err(error).with_context(|| format!("cannot copy {}", from.display()));
            }
            made.push(to.clone());
            after_copy(&to);
        }
        planned.push((from.clone(), to, hash));
    }

    // Verify every copy, read back from disk.
    for (from, to, wanted) in &planned {
        let size_ok = std::fs::metadata(from)
            .and_then(|source| Ok(source.len() == std::fs::metadata(to)?.len()))
            .unwrap_or(false);
        if !size_ok || hash(to).ok().as_ref() != Some(wanted) {
            undo(&made);
            bail!("{} did not copy intact, nothing was moved", from.display());
        }
    }

    // Only now delete the sources, and the folders that leaves empty.
    let mut moved = Vec::new();
    for (from, to, _) in planned {
        if let Err(error) = std::fs::remove_file(&from) {
            log::warn!("import: copied but cannot delete {}: {error}", from.display());
        }
        prune_source(&source, from.parent());
        moved.push(Moved { from, to });
    }
    Ok(moved)
}

/// Where a file goes, from its tags: `Artist/Album/NN - Title.ext`. A file already there with
/// the same bytes is reused; a different one makes this name ` (2)`, ` (3)` and so on.
fn destination(root: &Path, from: &Path, hash: &[u8]) -> Result<PathBuf> {
    let extension = from
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("audio")
        .to_ascii_lowercase();
    let track = tagged(from);
    let first = crate::downloads::path_in(root, &track, &extension);
    let stem = first
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Unknown")
        .to_owned();
    for n in 1.. {
        let candidate = match n {
            1 => first.clone(),
            n => first.with_file_name(format!("{stem} ({n}).{extension}")),
        };
        if !candidate.exists() || hash_of(&candidate).as_deref() == Some(hash) {
            return Ok(candidate);
        }
    }
    unreachable!()
}

/// A track carrying a file's tags, falling back to the file name for the title.
fn tagged(path: &Path) -> crate::Track {
    use lofty::file::TaggedFileExt as _;
    use lofty::prelude::Accessor as _;

    let file = lofty::read_from_path(path).ok();
    let tag = file.as_ref().and_then(|file| file.primary_tag().or(file.first_tag()));
    let text = |value: Option<std::borrow::Cow<'_, str>>| value.map(|value| value.into_owned()).unwrap_or_default();
    let name = match tag.map(|tag| text(tag.title())).filter(|title| !title.trim().is_empty()) {
        Some(title) => title,
        None => path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Unknown")
            .to_owned(),
    };
    crate::Track {
        id: None,
        name,
        playable: true,
        artists: tag.map(|tag| text(tag.artist())).unwrap_or_default(),
        artist_refs: Vec::new(),
        album: tag.map(|tag| text(tag.album())).unwrap_or_default(),
        album_id: None,
        cover: None,
        duration: std::time::Duration::ZERO,
        added_at: None,
        added_by: None,
        playcount: None,
        popularity: 0,
        explicit: false,
        track_number: tag.and_then(|tag| tag.track()).unwrap_or(0),
        disc_number: 0,
        tags: Vec::new(),
        languages: Vec::new(),
        credits: Vec::new(),
    }
}

fn hash(path: &Path) -> Result<Vec<u8>> {
    let mut file = std::fs::File::open(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(hasher.finalize().to_vec())
}

fn hash_of(path: &Path) -> Option<Vec<u8>> {
    hash(path).ok()
}

/// Removes empty folders from `from` up to and including `source`.
fn prune_source(source: &Path, mut from: Option<&Path>) {
    while let Some(dir) = from {
        if !dir.starts_with(source) || std::fs::remove_dir(dir).is_err() {
            break;
        }
        if dir == source {
            break;
        }
        from = dir.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of three tagged sine files made by ffmpeg, or `None` without ffmpeg.
    fn sample() -> Option<tempfile::TempDir> {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("old/Some Album");
        std::fs::create_dir_all(&source).unwrap();
        for (n, title) in [(1, "One"), (2, "Two"), (3, "Three")] {
            let made = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"])
                .args(["-metadata", &format!("title={title}"), "-metadata", "artist=Tester"])
                .args(["-metadata", "album=Sines", "-metadata", &format!("track={n}")])
                .arg(source.join(format!("{n}.mp3")))
                .status();
            if !made.is_ok_and(|status| status.success()) {
                return None;
            }
        }
        std::fs::write(source.join("cover.jpg"), b"not audio").unwrap();
        Some(dir)
    }

    #[test]
    fn a_verified_import_moves_files_into_the_layout() {
        let Some(dir) = sample() else {
            eprintln!("no ffmpeg, skipping");
            return;
        };
        let root = dir.path().join("music");
        let moved = import(&dir.path().join("old"), &root).unwrap();
        assert_eq!(moved.len(), 3);
        assert!(root.join("Tester/Sines/02 - Two.mp3").is_file());
        assert!(!dir.path().join("old/Some Album/1.mp3").exists());
        // The cover is not audio, so it and its folder stay.
        assert!(dir.path().join("old/Some Album/cover.jpg").exists());
    }

    #[test]
    fn a_bad_copy_leaves_the_source_untouched() {
        let Some(dir) = sample() else {
            eprintln!("no ffmpeg, skipping");
            return;
        };
        let source = dir.path().join("old");
        let before: Vec<(PathBuf, Vec<u8>)> = scan(&source)
            .unwrap()
            .into_iter()
            .map(|path| (path.clone(), std::fs::read(&path).unwrap()))
            .collect();
        let root = dir.path().join("music");
        let damage = |copy: &Path| {
            if copy.ends_with("02 - Two.mp3") {
                let mut bytes = std::fs::read(copy).unwrap();
                bytes[100] ^= 0xff;
                std::fs::write(copy, bytes).unwrap();
            }
        };
        assert!(run(&source, &root, &damage).is_err());
        for (path, bytes) in before {
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "{} changed", path.display());
        }
        assert!(scan(&root).unwrap().is_empty(), "the copies were taken back");
    }

    #[test]
    fn overlapping_folders_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("music");
        std::fs::create_dir_all(root.join("inner")).unwrap();
        assert!(import(&root.join("inner"), &root).is_err());
        assert!(import(dir.path(), &root).is_err());
    }
}
