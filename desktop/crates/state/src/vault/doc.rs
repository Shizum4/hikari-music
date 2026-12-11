
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileDoc {
    pub v: u8,
    pub profile: DocProfile,
    pub likes: Likes,
    pub playlists: BTreeMap<String, PlaylistEntry>,
    pub history: Vec<Play>,
    pub downloads: BTreeMap<String, Entry<DocTrack>>,
    pub settings: BTreeMap<String, Setting>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocProfile {
    pub id: String,
    pub name: String,
    pub photo: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Likes {
    pub songs: BTreeMap<String, Entry<DocTrack>>,
    pub albums: BTreeMap<String, Entry<DocRef>>,
    pub playlists: BTreeMap<String, Entry<DocRef>>,
    pub artists: BTreeMap<String, Entry<DocRef>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Entry<T> {
    Live { at: u64, item: T },
    Gone(Tombstone),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tombstone {
    pub at: u64,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PlaylistEntry {
    Live(DocPlaylist),
    Gone(Tombstone),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DocPlaylist {
    pub at: u64,
    pub name: String,
    pub items: Vec<DocTrack>,
    pub keep_in_sync: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Play {
    pub id: String,
    pub at: u64,
    pub track: DocTrack,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub at: u64,
    pub value: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocTrack {
    pub source: String,
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    pub duration: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocRef {
    pub source: String,
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

pub const HISTORY_LIMIT: usize = 5000;

impl<T> Entry<T> {
    pub fn live(&self) -> Option<&T> {
        match self {
            Entry::Live { item, .. } => Some(item),
            Entry::Gone(_) => None,
        }
    }

    pub fn tombstone(at: u64) -> Self {
        Entry::Gone(Tombstone { at, deleted: true })
    }
}

impl PlaylistEntry {
    pub fn live(&self) -> Option<&DocPlaylist> {
        match self {
            PlaylistEntry::Live(playlist) => Some(playlist),
            PlaylistEntry::Gone(_) => None,
        }
    }

    pub fn live_mut(&mut self) -> Option<&mut DocPlaylist> {
        match self {
            PlaylistEntry::Live(playlist) => Some(playlist),
            PlaylistEntry::Gone(_) => None,
        }
    }
}

impl ProfileDoc {
    pub fn new(name: &str, at: u64) -> Self {
        Self {
            v: 1,
            profile: DocProfile {
                id: uuid(),
                name: name.to_owned(),
                photo: String::new(),
                at,
            },
            likes: Likes::default(),
            playlists: BTreeMap::new(),
            history: Vec::new(),
            downloads: BTreeMap::new(),
            settings: BTreeMap::new(),
        }
    }
}

impl DocTrack {
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.id)
    }
}

impl DocRef {
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.id)
    }
}

pub fn uuid() -> String {
    let mut bytes: [u8; 16] = fastrand::u128(..).to_le_bytes();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROTOCOL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../protocol");

    #[test]
    fn protocol_fixtures_round_trip() {
        let mut seen = 0;
        for entry in std::fs::read_dir(format!("{PROTOCOL}/fixtures/valid")).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.starts_with("profile-doc.") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            let doc: ProfileDoc = serde_json::from_value(value.clone())
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(serde_json::to_value(&doc).unwrap(), value, "{name}");
            seen += 1;
        }
        assert!(seen >= 2);
    }

    #[test]
    fn uuid_has_the_protocol_shape() {
        let id = uuid();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(
            id.chars()
                .all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
    }
}
