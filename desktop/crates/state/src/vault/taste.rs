//! The Home sections drawn from one profile's own likes and history, with no provider involved.

use std::collections::HashMap;

use super::doc::{DocTrack, Entry, ProfileDoc};

/// How many songs one local Home section holds at most.
const SECTION: usize = 20;
/// A liked song played within this long is not "back in rotation".
const ROTATION: u64 = 30 * 24 * 60 * 60 * 1000;

/// A profile's own taste, as three short lists of songs, best first.
#[derive(Debug, Default, PartialEq)]
pub struct Taste {
    /// The newest likes, each a seed for a radio.
    pub from_likes: Vec<DocTrack>,
    /// The songs played most often.
    pub played_most: Vec<DocTrack>,
    /// Liked songs not played for a while, the ones played most before first.
    pub back_in_rotation: Vec<DocTrack>,
}

/// Builds the lists from `doc` as of `now` (epoch ms).
pub fn taste(doc: &ProfileDoc, now: u64) -> Taste {
    // plays and the newest play per song key
    let mut plays: HashMap<String, (usize, u64, &DocTrack)> = HashMap::new();
    for play in &doc.history {
        let slot = plays
            .entry(play.track.key())
            .or_insert((0, play.at, &play.track));
        slot.0 += 1;
        slot.1 = slot.1.max(play.at);
    }

    let mut likes: Vec<(u64, &DocTrack)> = doc
        .likes
        .songs
        .values()
        .filter_map(|entry| match entry {
            Entry::Live { at, item } => Some((*at, item)),
            Entry::Gone(_) => None,
        })
        .collect();
    likes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.key().cmp(&b.1.key())));

    let mut most: Vec<&(usize, u64, &DocTrack)> =
        plays.values().filter(|(count, ..)| *count > 1).collect();
    most.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.cmp(&a.1))
            .then_with(|| a.2.key().cmp(&b.2.key()))
    });

    let mut rotation: Vec<(usize, u64, &DocTrack)> = likes
        .iter()
        .filter_map(|(liked, track)| match plays.get(&track.key()) {
            Some((count, last, _)) if now.saturating_sub(*last) > ROTATION => {
                Some((*count, *last, *track))
            }
            None if now.saturating_sub(*liked) > ROTATION => Some((0, *liked, *track)),
            _ => None,
        })
        .collect();
    rotation.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

    Taste {
        from_likes: likes
            .iter()
            .take(SECTION)
            .map(|(_, track)| (*track).clone())
            .collect(),
        played_most: most
            .iter()
            .take(SECTION)
            .map(|(.., track)| (*track).clone())
            .collect(),
        back_in_rotation: rotation
            .iter()
            .take(SECTION)
            .map(|(.., track)| (*track).clone())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::doc::Play;

    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn song(id: &str) -> DocTrack {
        DocTrack {
            source: "yt".into(),
            id: id.into(),
            title: id.into(),
            artist: "a".into(),
            album: None,
            duration: 0,
            cover: None,
        }
    }

    fn doc(likes: &[(&str, u64)], history: &[(&str, u64)]) -> ProfileDoc {
        let mut doc: ProfileDoc = serde_json::from_value(serde_json::json!({
            "v": 1,
            "profile": {"id": "x", "name": "x", "photo": "", "at": 0},
            "likes": {"songs": {}, "albums": {}, "playlists": {}, "artists": {}},
            "playlists": {}, "history": [], "downloads": {}, "settings": {}
        }))
        .unwrap();
        for (id, at) in likes {
            doc.likes.songs.insert(
                format!("yt:{id}"),
                Entry::Live {
                    at: *at,
                    item: song(id),
                },
            );
        }
        doc.history = history
            .iter()
            .enumerate()
            .map(|(n, (id, at))| Play {
                id: n.to_string(),
                at: *at,
                track: song(id),
            })
            .collect();
        doc
    }

    fn ids(tracks: &[DocTrack]) -> Vec<&str> {
        tracks.iter().map(|track| track.id.as_str()).collect()
    }

    #[test]
    fn sections_come_from_likes_and_history() {
        let now = 100 * DAY;
        let doc = doc(
            &[("old", DAY), ("new", 99 * DAY), ("dusty", 2 * DAY)],
            &[
                ("new", 99 * DAY),
                ("hit", 98 * DAY),
                ("hit", 97 * DAY),
                ("hit", 96 * DAY),
                ("dusty", 10 * DAY),
                ("dusty", 9 * DAY),
            ],
        );
        let taste = taste(&doc, now);
        assert_eq!(ids(&taste.from_likes), ["new", "dusty", "old"]);
        // a song played once is not "most"
        assert_eq!(ids(&taste.played_most), ["hit", "dusty"]);
        // liked, not heard for 30 days: played before first, then never-played likes
        assert_eq!(ids(&taste.back_in_rotation), ["dusty", "old"]);
    }
}
