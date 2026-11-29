//! The profile schema and the last-writer-wins merge from protocol/check.py.

use std::{cmp::Ordering, collections::HashMap};

use anyhow::{Result, anyhow};
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};

const PROFILE_SCHEMA: &str = include_str!("../../../../../protocol/schema/profile-doc.json");
const COMMON_SCHEMA: &str = include_str!("../../../../../protocol/schema/common.json");
const HISTORY_LIMIT: usize = 5000;

pub(super) fn validator() -> Result<jsonschema::Validator> {
    let common: Value = serde_json::from_str(COMMON_SCHEMA)?;
    let profile: Value = serde_json::from_str(PROFILE_SCHEMA)?;
    let registry = jsonschema::Registry::new()
        .add("https://protocol.hikari-music.invalid/schema/common.json", common)?
        .prepare()?;
    jsonschema::draft202012::options()
        .with_registry(&registry)
        .build(&profile)
        .map_err(|error| anyhow!("invalid embedded profile schema: {error}"))
}

/// Wire IDs are UUIDs, independently of GPUI's local profile IDs.
pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
}

pub(super) fn profile_id(doc: &Value) -> Option<&str> {
    doc.get("profile")?.get("id")?.as_str().filter(|id| valid_id(id))
}

pub(super) fn valid_doc(validator: &jsonschema::Validator, doc: &Value) -> bool {
    validator.is_valid(doc)
        && uses_integer_tokens(doc)
        && ["songs", "albums", "playlists", "artists"]
            .iter()
            .map(|kind| &doc["likes"][kind])
            .chain([&doc["downloads"]])
            .all(|map| {
                map.as_object().unwrap().iter().all(|(key, entry)| {
                    entry.get("item").is_none_or(|item| {
                        item["source"].as_str().zip(item["id"].as_str()).is_some_and(
                            |(source, id)| key.split_once(':') == Some((source, id)),
                        )
                    })
                })
            })
}

// The desktop vault and reference merge use integer milliseconds and settings.
fn uses_integer_tokens(value: &Value) -> bool {
    match value {
        Value::Number(number) => number.is_i64() || number.is_u64(),
        Value::Array(items) => items.iter().all(uses_integer_tokens),
        Value::Object(fields) => fields.values().all(uses_integer_tokens),
        _ => true,
    }
}

pub(super) fn revision(doc: &Value) -> String {
    format!("{:x}", Sha256::digest(canonical(doc)))
}

fn canonical(value: &Value) -> Vec<u8> {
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

/// Merge two validated documents for the same profile.
pub(super) fn merge(left: &Value, right: &Value) -> Value {
    debug_assert_eq!(profile_id(left), profile_id(right));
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
