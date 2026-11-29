//! Shared disk transactions for the GUI and the headless sync hub.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Write as _},
    path::{Path, PathBuf},
};

use std::{cmp::Ordering, collections::HashMap};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

const HISTORY_LIMIT: usize = 5000;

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

// The last-writer-wins merge, shared by the GUI vault and the hub.

pub fn canonical(value: &Value) -> Vec<u8> {
    let mut value = value.clone();
    value.sort_all_objects();
    serde_json::to_vec(&value).expect("JSON values serialize")
}

fn winner<'a>(left: &'a Value, right: &'a Value) -> &'a Value {
    let order = left["at"]
        .as_u64()
        .cmp(&right["at"].as_u64())
        .then_with(|| tombstone(left).cmp(&tombstone(right)))
        .then_with(|| canonical(left).cmp(&canonical(right)));
    match order {
        Ordering::Less => right,
        _ => left,
    }
}

fn tombstone(entry: &Value) -> bool {
    entry.get("deleted") == Some(&Value::Bool(true))
}

fn merge_map(left: &Value, right: &Value) -> Map<String, Value> {
    let left = left.as_object().unwrap();
    let right = right.as_object().unwrap();
    let mut merged = left.clone();
    for (key, entry) in right {
        let value = left.get(key).map_or(entry, |before| winner(before, entry));
        merged.insert(key.clone(), value.clone());
    }
    merged
}

/// Merge two validated documents for the same profile (protocol/check.py `merge`).
pub fn merge(left: &Value, right: &Value) -> Value {
    debug_assert_eq!(left["profile"]["id"], right["profile"]["id"]);
    let mut events = HashMap::<&str, &Value>::new();
    for history in [&left["history"], &right["history"]] {
        for event in history.as_array().unwrap() {
            let id = event["id"].as_str().unwrap();
            events.entry(id).and_modify(|before| *before = winner(before, event)).or_insert(event);
        }
    }
    let mut history: Vec<_> = events.into_iter().collect();
    history.sort_unstable_by(|(a_id, a), (b_id, b)| {
        b["at"].as_u64().cmp(&a["at"].as_u64()).then_with(|| b_id.cmp(a_id))
    });
    let history: Vec<_> = history.into_iter().take(HISTORY_LIMIT).map(|(_, value)| value).collect();
    json!({
        "v": 1,
        "profile": winner(&left["profile"], &right["profile"]),
        "likes": {
            "songs": merge_map(&left["likes"]["songs"], &right["likes"]["songs"]),
            "albums": merge_map(&left["likes"]["albums"], &right["likes"]["albums"]),
            "playlists": merge_map(&left["likes"]["playlists"], &right["likes"]["playlists"]),
            "artists": merge_map(&left["likes"]["artists"], &right["likes"]["artists"]),
        },
        "playlists": merge_map(&left["playlists"], &right["playlists"]),
        "history": history,
        "downloads": merge_map(&left["downloads"], &right["downloads"]),
        "settings": merge_map(&left["settings"], &right["settings"]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_matches_the_protocol_fixtures_both_ways() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../protocol/fixtures/merge");
        let mut seen = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            let (local, remote) = (&case["local"], &case["remote"]);
            assert_eq!(merge(local, remote), case["expected"], "{}", path.display());
            assert_eq!(merge(remote, local), case["expected"], "{} reversed", path.display());
            assert_eq!(merge(&case["expected"], &case["expected"]), case["expected"]);
            seen += 1;
        }
        assert!(seen >= 9);
    }
}
