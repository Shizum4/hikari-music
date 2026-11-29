use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context as _, Result};
use async_trait::async_trait;

use crate::lyrics::{LOCAL, lrc};
use crate::{Lyrics, LyricsHit, LyricsProvider, LyricsQuery};

use super::{tags, wire};

/// Wins a tie against most services without outranking a better kind of sheet.
const TRUST: u32 = 100;

/// Extensions a lyrics file beside the track may carry. Linux filesystems tell the two apart.
const SIDECARS: [&str; 2] = ["lrc", "LRC"];

/// Reads the lyrics of a local file: an `.lrc` file beside it, else what its own tags carry.
/// Any other track gets no answer.
pub struct LocalLyrics;

#[async_trait]
impl LyricsProvider for LocalLyrics {
    fn name(&self) -> &'static str {
        LOCAL
    }

    async fn search(&self, query: &LyricsQuery) -> Result<Vec<LyricsHit>> {
        let Some(path) = query
            .track
            .as_ref()
            .and_then(|track| wire::path_from_track_id(&track.id))
        else {
            return Ok(Vec::new());
        };
        let path = path.to_path_buf();
        let read = tokio::task::spawn_blocking(move || read(&path));
        let Some(lyrics) = read.await.context("local lyrics task panicked")?? else {
            return Ok(Vec::new());
        };
        Ok(vec![LyricsHit {
            source: LOCAL,
            trust: TRUST,
            lyrics,
            instrumental: false,
            title: query.title.clone(),
            artist: query.artist.clone(),
            album: query.album.clone(),
            duration: Some(query.duration),
            writers: Vec::new(),
        }])
    }
}

/// The `.lrc` file of the same name wins, since someone put it there for this track; the tags are
/// the fallback when the sidecar is missing or empty.
fn read(path: &Path) -> Result<Option<Lyrics>> {
    match sidecar(path) {
        Some(lyrics) => Ok(Some(lyrics)),
        None => tags::lyrics(path),
    }
}

/// Timed or plain lyrics from the file next to the audio.
fn sidecar(path: &Path) -> Option<Lyrics> {
    let text = SIDECARS.iter().find_map(|extension| {
        let lrc_path = path.with_extension(extension);
        match fs::read_to_string(&lrc_path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => {
                log::warn!("lyrics: cannot read {}: {error}", lrc_path.display());
                None
            }
        }
    })?;
    let text = text.trim_start_matches('\u{feff}').trim();
    let lines = lrc::parse(text);
    if lines.is_empty() {
        return (!text.is_empty()).then(|| Lyrics::plain(text));
    }
    Some(Lyrics::Synced {
        lines: lines.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn reads_plain_and_timed_download_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("song.opus");
        let plain = Lyrics::plain("Sample lyric");
        assert!(crate::downloads::write_lrc(&audio, &plain).is_ok());
        assert_eq!(sidecar(&audio), Some(plain));
        let timed = Lyrics::Synced {
            lines: vec![crate::LyricsLine {
                start: Duration::from_millis(1230),
                text: "Sample lyric".to_owned(),
                end: None,
                romanized: None,
                words: None,
                secondary: Vec::new(),
                voice: crate::Voice::Lead,
            }]
            .into(),
        };
        let sidecar_path = crate::downloads::write_lrc(&audio, &timed).unwrap();
        assert_eq!(
            fs::read_to_string(sidecar_path).unwrap(),
            "[00:01.23]Sample lyric\n"
        );
        assert!(
            matches!(sidecar(&audio), Some(Lyrics::Synced { lines }) if lines[0].start == Duration::from_millis(1230))
        );
    }
}
