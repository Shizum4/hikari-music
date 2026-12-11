
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use music::{Lyrics as Sheet, LyricsHit};
use serde::{Deserialize, Serialize};

const VERSION: u32 = 3;
const PASSING: bool = cfg!(debug_assertions);
const CAPACITY: usize = 500;

#[derive(Deserialize)]
struct Vault {
    version: u32,
    #[serde(default)]
    entries: HashMap<String, Kept>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    stored: u64,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    hits: Vec<Held>,
}

#[derive(Serialize, Deserialize)]
struct Held {
    source: String,
    #[serde(default)]
    trust: u32,
    lyrics: Sheet,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration: Option<Duration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    writers: Vec<String>,
}

pub(crate) struct Unsaved {
    key: String,
    kept: Kept,
}

#[derive(Clone)]
pub(crate) struct Sheets {
    cache: storage::Cache,
}

impl Sheets {
    pub(crate) fn new(cache: storage::Cache) -> Self {
        Self { cache }
    }

    pub(crate) fn get(&self, key: &str, known: &[&'static str]) -> Option<(Vec<LyricsHit>, bool)> {
        if PASSING {
            return None;
        }
        let value = self
            .cache
            .lyrics(key, VERSION)
            .inspect_err(|error| log::warn!("lyrics: cannot read the cached sheet: {error:#}"))
            .ok()??;
        let kept: Kept = serde_json::from_str(&value)
            .inspect_err(|error| log::warn!("lyrics: cannot read the cached sheet: {error}"))
            .ok()?;
        let instrumental = kept.instrumental;
        let hits: Vec<LyricsHit> = kept
            .hits
            .into_iter()
            .filter_map(|held| held.hit(known))
            .collect();
        (!hits.is_empty() || instrumental).then_some((hits, instrumental))
    }

    pub(crate) fn unsaved(key: String, hits: &[LyricsHit], instrumental: bool) -> Unsaved {
        Unsaved {
            key,
            kept: Kept {
                stored: now(),
                instrumental,
                hits: hits.iter().map(Held::of).collect(),
            },
        }
    }

    pub(crate) fn save(&self, unsaved: Vec<Unsaved>) {
        if PASSING || unsaved.is_empty() {
            return;
        }
        if let Err(error) = self.keep(unsaved.into_iter().map(|entry| (entry.key, entry.kept))) {
            log::warn!("lyrics: cannot save the cached sheets: {error:#}");
        }
    }

    pub(crate) fn migrate(&self) {
        if PASSING {
            return;
        }
        let path = legacy_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                log::warn!("lyrics: cannot read {}: {error}", path.display());
                return;
            }
        };
        let vault: Option<Vault> = serde_json::from_slice(&bytes)
            .inspect_err(|error| log::warn!("lyrics: cannot read the old cached sheets: {error}"))
            .ok();
        drop(bytes);
        if let Some(vault) = vault.filter(|vault| vault.version == VERSION) {
            let moved = vault.entries.len();
            if let Err(error) = self.keep(vault.entries) {
                log::warn!("lyrics: cannot move the cached sheets: {error:#}");
                return;
            }
            log::info!("lyrics: moved {moved} cached sheets into the cache database");
        }
        if let Err(error) = fs::remove_file(&path) {
            log::warn!("lyrics: cannot remove {}: {error}", path.display());
        }
    }

    fn keep(&self, entries: impl IntoIterator<Item = (String, Kept)>) -> anyhow::Result<()> {
        let rows = entries.into_iter().filter_map(|(key, kept)| {
            let value = serde_json::to_string(&kept)
                .inspect_err(|error| log::warn!("lyrics: cannot serialize a sheet: {error}"))
                .ok()?;
            Some((key, i64::try_from(kept.stored).unwrap_or(i64::MAX), value))
        });
        self.cache.keep_lyrics(VERSION, rows, CAPACITY)
    }
}

impl Held {
    fn of(hit: &LyricsHit) -> Self {
        Self {
            source: hit.source.to_owned(),
            trust: hit.trust,
            lyrics: hit.lyrics.clone(),
            instrumental: hit.instrumental,
            title: hit.title.clone(),
            artist: hit.artist.clone(),
            album: hit.album.clone(),
            duration: hit.duration,
            writers: hit.writers.clone(),
        }
    }

    fn hit(self, known: &[&'static str]) -> Option<LyricsHit> {
        let source = known.iter().copied().find(|name| *name == self.source)?;
        Some(LyricsHit {
            source,
            trust: self.trust,
            lyrics: self.lyrics,
            instrumental: self.instrumental,
            title: self.title,
            artist: self.artist,
            album: self.album,
            duration: self.duration,
            writers: self.writers,
        })
    }
}

fn legacy_path() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("hikari-music")
        .join("lyrics.json")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
