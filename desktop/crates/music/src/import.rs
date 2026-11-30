//! Importing a folder of the user's own files: a real move into the music root's
//! `Artist/Album/NN - Title.ext` layout, done so that nothing can be lost.
//!
//! Every file is copied first, then every copy is read back from disk and checked against its
//! source (size and SHA-256). Once verified, the originals are staged for deletion so a
//! failed move can be rolled back. Covers, cue sheets and other unselected files stay put.

use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use sha2::{Digest as _, Sha256};

/// One file that was moved.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
    pub removed_source: bool,
}

/// The exact folder and files shown in the confirmation dialog.
pub struct ImportPlan {
    pub source: PathBuf,
    files: Vec<PathBuf>,
}

impl ImportPlan {
    pub fn prepare(source: &Path) -> Result<Self> {
        let source = source
            .canonicalize()
            .context("cannot open the source folder")?;
        let files = scan(&source)?;
        if files.is_empty() {
            bail!("no audio files in {}", source.display());
        }
        Ok(Self { source, files })
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn execute(self, root: &Path) -> Result<Vec<Moved>> {
        run(self, root, &|_| {})
    }
}

/// The audio files under `source`, sorted, for the confirm dialog's count and the import.
fn scan(source: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut stack = vec![source.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in
            std::fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))?
        {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        crate::downloads::AUDIO_EXTENSIONS
                            .contains(&ext.to_ascii_lowercase().as_str())
                    })
            {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Runs a confirmed plan, with a hook to simulate corruption in tests.
fn run(plan: ImportPlan, root: &Path, after_copy: &dyn Fn(&Path)) -> Result<Vec<Moved>> {
    let ImportPlan { source, files } = plan;
    if source.canonicalize()? != source || scan(&source)? != files {
        bail!("the source folder changed after confirmation");
    }
    let _writes = crate::downloads::FILE_WRITES
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    std::fs::create_dir_all(root).with_context(|| format!("cannot create {}", root.display()))?;
    let root = root
        .canonicalize()
        .context("cannot open the music folder")?;
    if source.starts_with(&root) || root.starts_with(&source) {
        bail!("the folder overlaps the music folder, nothing was moved");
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
            let copied = (|| -> Result<()> {
                let parent = to.parent().context("missing destination folder")?;
                std::fs::create_dir_all(parent)?;
                let mut staged = tempfile::NamedTempFile::new_in(parent)?;
                io::copy(&mut std::fs::File::open(from)?, staged.as_file_mut())?;
                staged.as_file().sync_all()?;
                staged.persist_noclobber(&to)?;
                Ok(())
            })();
            if let Err(error) = copied {
                undo(&made);
                crate::downloads::prune_empty(&root, to.parent());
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
        if !size_ok
            || hash(to).ok().as_ref() != Some(wanted)
            || hash(from).ok().as_ref() != Some(wanted)
        {
            undo(&made);
            bail!("{} did not copy intact, nothing was moved", from.display());
        }
    }

    if !scan(&source).is_ok_and(|current| current == files) {
        undo(&made);
        bail!("the source folder changed during import");
    }

    // Stage originals on the source filesystem, so a failure can put back files already moved.
    let stash = match tempfile::Builder::new()
        .prefix(".hikari-import-")
        .tempdir_in(&source)
    {
        Ok(stash) => stash.keep(),
        Err(error) => {
            undo(&made);
            return Err(error).context("cannot stage the originals for deletion");
        }
    };
    if let Err((error, restored)) = stage_sources(planned.iter().map(|(from, _, _)| from), &stash) {
        if restored {
            undo(&made);
            std::fs::remove_dir(&stash).ok();
            return Err(error);
        }
        bail!(
            "{error:#}; verified copies were kept, and originals are recoverable in {}",
            stash.display()
        );
    }

    let mut moved = Vec::new();
    for (index, (from, to, _)) in planned.into_iter().enumerate() {
        let saved = stash.join(index.to_string());
        let removed_source = std::fs::remove_file(&saved)
            .map_err(|error| {
                log::warn!(
                    "import: could not remove verified original {}: {error}",
                    saved.display()
                );
            })
            .is_ok();
        moved.push(Moved {
            from,
            to,
            removed_source,
        });
    }
    std::fs::remove_dir(&stash).ok();
    for file in &moved {
        prune_source(&source, file.from.parent());
    }
    Ok(moved)
}

fn stage_sources<'a>(
    files: impl Iterator<Item = &'a PathBuf>,
    stash: &Path,
) -> std::result::Result<(), (anyhow::Error, bool)> {
    let mut staged: Vec<(&PathBuf, PathBuf)> = Vec::new();
    for (index, from) in files.enumerate() {
        let to = stash.join(index.to_string());
        if let Err(error) = std::fs::rename(from, &to) {
            let mut restored = true;
            for (from, to) in staged.into_iter().rev() {
                if let Err(error) = std::fs::rename(&to, from) {
                    log::error!("import: could not restore {}: {error}", to.display());
                    restored = false;
                }
            }
            return Err((
                anyhow::Error::from(error).context(format!("cannot move {}", from.display())),
                restored,
            ));
        }
        staged.push((from, to));
    }
    Ok(())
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
    crate::downloads::check_parent(root, &first)?;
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
        match candidate.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if !crate::downloads::sidecar_in_use(&candidate, &extension) {
                    return Ok(candidate);
                }
            }
            Err(error) => return Err(error.into()),
            Ok(info) if info.is_file() && hash_of(&candidate).as_deref() == Some(hash) => {
                return Ok(candidate);
            }
            Ok(_) => {}
        }
    }
    unreachable!()
}

/// A track carrying a file's tags, falling back to the file name for the title.
fn tagged(path: &Path) -> crate::Track {
    use lofty::file::TaggedFileExt as _;
    use lofty::prelude::Accessor as _;

    let file = lofty::read_from_path(path).ok();
    let tag = file
        .as_ref()
        .and_then(|file| file.primary_tag().or(file.first_tag()));
    let text = |value: Option<std::borrow::Cow<'_, str>>| {
        value.map(|value| value.into_owned()).unwrap_or_default()
    };
    let name = match tag
        .map(|tag| text(tag.title()))
        .filter(|title| !title.trim().is_empty())
    {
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

pub(crate) fn hash(path: &Path) -> Result<Vec<u8>> {
    let mut file =
        std::fs::File::open(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)
        .with_context(|| format!("cannot read {}", path.display()))?;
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
                .args([
                    "-metadata",
                    &format!("title={title}"),
                    "-metadata",
                    "artist=Tester",
                ])
                .args([
                    "-metadata",
                    "album=Sines",
                    "-metadata",
                    &format!("track={n}"),
                ])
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
        let moved = ImportPlan::prepare(&dir.path().join("old"))
            .unwrap()
            .execute(&root)
            .unwrap();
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
        assert!(run(ImportPlan::prepare(&source).unwrap(), &root, &damage).is_err());
        for (path, bytes) in before {
            assert_eq!(
                std::fs::read(&path).unwrap(),
                bytes,
                "{} changed",
                path.display()
            );
        }
        assert!(
            scan(&root).unwrap().is_empty(),
            "the copies were taken back"
        );
    }

    #[test]
    fn overlapping_folders_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("music");
        std::fs::create_dir_all(root.join("inner")).unwrap();
        std::fs::write(root.join("inner/song.mp3"), b"audio").unwrap();
        for source in [root.join("inner"), dir.path().to_owned()] {
            assert!(
                ImportPlan::prepare(&source)
                    .unwrap()
                    .execute(&root)
                    .is_err()
            );
        }
    }

    #[test]
    fn a_failed_source_move_restores_already_staged_files() {
        let temp = tempfile::tempdir().unwrap();
        let stash = tempfile::tempdir_in(temp.path()).unwrap();
        let first = temp.path().join("first.mp3");
        let missing = temp.path().join("missing.mp3");
        std::fs::write(&first, b"audio").unwrap();
        let (_, restored) =
            stage_sources([&first, &missing].into_iter(), stash.path()).unwrap_err();
        assert!(restored);
        assert_eq!(std::fs::read(first).unwrap(), b"audio");
        assert_eq!(std::fs::read_dir(stash.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn changed_selection_and_linked_destinations_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let root = dir.path().join("music");
        let outside = dir.path().join("outside");
        for path in [&source, &root, &outside] {
            std::fs::create_dir(path).unwrap();
        }
        std::fs::write(source.join("a.mp3"), b"audio").unwrap();
        std::os::unix::fs::symlink(&outside, source.join("linked")).unwrap();
        let plan = ImportPlan::prepare(&source).unwrap();
        assert_eq!(plan.len(), 1);
        std::fs::write(source.join("b.mp3"), b"more audio").unwrap();
        assert!(plan.execute(&root).is_err());
        std::os::unix::fs::symlink(&outside, root.join("Unknown")).unwrap();
        assert!(
            ImportPlan::prepare(&source)
                .unwrap()
                .execute(&root)
                .is_err()
        );
        assert_eq!(scan(&source).unwrap().len(), 2);
        assert_eq!(std::fs::read_dir(outside).unwrap().count(), 0);
    }
}
