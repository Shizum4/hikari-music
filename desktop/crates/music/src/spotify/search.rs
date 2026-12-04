use anyhow::{Context as _, Result};
use librespot_core::Session;

use crate::Track;
use crate::spotify::collection;

const TRACK_PREFIX: &str = "spotify:track:";

pub async fn search(session: &Session, query: &str) -> Result<Vec<Track>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }

    let uri = format!("spotify:search:{}", escaped(query));
    let context = session
        .spclient()
        .get_context(&uri)
        .await
        .context("cannot resolve the search context")?;

    let uris: Vec<String> = context
        .pages
        .iter()
        .flat_map(|page| page.tracks.iter())
        .filter_map(|track| track.uri.clone())
        .filter(|uri| uri.starts_with(TRACK_PREFIX))
        .collect();
    if uris.is_empty() {
        return Ok(Vec::new());
    }

    let known = collection::metadata(session, &uris).await?;
    Ok(uris
        .iter()
        .filter_map(|uri| known.get(uri).cloned())
        .collect())
}

pub(super) fn same_recording(original: &Track, candidate: &Track) -> bool {
    let key = |value: &str| {
        value
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let artists = key(&original.artists);
    candidate.playable
        && key(&original.name) == key(&candidate.name)
        && !artists.is_empty()
        && artists.strip_suffix(" topic").unwrap_or(&artists) == key(&candidate.artists)
        && (original.duration.is_zero()
            || original.duration.abs_diff(candidate.duration) <= std::time::Duration::from_secs(5))
}

fn escaped(query: &str) -> String {
    query
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            b' ' => "+".to_owned(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{escaped, same_recording};
    use crate::Track;
    use std::time::Duration;

    #[test]
    fn matches_the_recording_without_substituting_live_or_other_artists() {
        let original = Track {
            id: Some("abcdefghijk".into()),
            name: "A Song!".into(),
            playable: true,
            artists: "The Artist - Topic".into(),
            artist_refs: Vec::new(),
            album: String::new(),
            album_id: None,
            cover: None,
            duration: Duration::from_secs(190),
            added_at: None,
            added_by: None,
            playcount: None,
            popularity: 0,
            explicit: false,
            track_number: 0,
            disc_number: 0,
            tags: Vec::new(),
            languages: Vec::new(),
            credits: Vec::new(),
        };
        let mut candidate = original.clone();
        candidate.name = "A Song".into();
        candidate.artists = "The Artist".into();
        assert!(same_recording(&original, &candidate));
        candidate.name = "A Song (Live)".into();
        assert!(!same_recording(&original, &candidate));
        candidate.name = "A Song".into();
        candidate.duration = Duration::from_secs(215);
        assert!(!same_recording(&original, &candidate));
        candidate.duration = original.duration;
        candidate.artists = "Cover Artist".into();
        assert!(!same_recording(&original, &candidate));

        let mut missing = original.clone();
        missing.id = Some("unmatched".into());
        let mut tracks = vec![original, missing];
        let id = tracks[0].id.clone().unwrap();
        candidate.id = Some("youtube0000".into());
        candidate.artists = "The Artist".into();
        let matches = std::collections::HashMap::from([(id, candidate.clone())]);
        assert_eq!(super::super::apply_matches(&mut tracks, &matches), 1);
        assert_eq!(tracks, vec![candidate]);
    }

    #[test]
    fn keeps_latin_and_folds_spaces() {
        assert_eq!(escaped("queen bohemian"), "queen+bohemian");
    }

    #[test]
    fn percent_encodes_utf8() {
        assert_eq!(escaped("дора"), "%D0%B4%D0%BE%D1%80%D0%B0");
        assert_eq!(escaped("sigur rós"), "sigur+r%C3%B3s");
    }
}
