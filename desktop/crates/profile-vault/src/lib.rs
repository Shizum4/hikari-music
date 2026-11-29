//! Shared disk transactions for the GUI and the headless sync hub.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Write as _},
    path::{Path, PathBuf},
};

use serde::{Serialize, de::DeserializeOwned};

/// The exact same state location is used by the desktop and the headless process.
pub fn state_root() -> io::Result<PathBuf> {
    dirs::state_dir()
        .map(|root| root.join("hikari-music"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no per-user state directory"))
}

/// Lock the stable sidecar, never the document inode, which is replaced on each write.
pub struct Transaction<'a> {
    dir: &'a Path,
    _lock: File,
}

impl<'a> Transaction<'a> {
    pub fn open(dir: &'a Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(".vault.lock"))?;
        lock.lock()?;
        Ok(Self { dir, _lock: lock })
    }

    /// The GUI uses local IDs. Imported profiles use their protocol UUID as the local ID.
    pub fn ids(&self) -> io::Result<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json"))
                && valid_id(id)
                && entry.file_type()?.is_file()
            {
                ids.push(id.to_owned());
            }
        }
        ids.sort_unstable();
        Ok(ids)
    }

    pub fn read<T: DeserializeOwned>(&self, id: &str) -> io::Result<Option<T>> {
        read(self.dir, id)
    }

    /// Persist a complete document before releasing the cross-process lock.
    pub fn write(&self, id: &str, document: &impl Serialize) -> io::Result<()> {
        let path = path(self.dir, id)?;
        let mut temp = tempfile::NamedTempFile::new_in(self.dir)?;
        {
            let mut writer = BufWriter::new(temp.as_file_mut());
            serde_json::to_writer(&mut writer, document)?;
            writer.flush()?;
        }
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }
}

/// An atomic read can run without the write lock when the result is for display only.
pub fn read<T: DeserializeOwned>(dir: &Path, id: &str) -> io::Result<Option<T>> {
    match File::open(path(dir, id)?) {
        Ok(file) => Ok(Some(serde_json::from_reader(BufReader::new(file))?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn path(dir: &Path, id: &str) -> io::Result<PathBuf> {
    if !valid_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid local profile ID"));
    }
    Ok(dir.join(format!("{id}.json")))
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id != "files"
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}
