//! A Google Takeout of YouTube and YouTube Music: library songs (likes), playlists and the
//! YouTube Music part of the watch history.
//!
//! Folder and file names are translated per account language, so files are recognised by their
//! contents: CSV headers, the history page's markup, or the history JSON's keys.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    pub title: String,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    pub song: Song,
    /// Unix milliseconds.
    pub at: u64,
}

#[derive(Debug, Default)]
pub struct Takeout {
    pub likes: Vec<Song>,
    pub playlists: Vec<Playlist>,
    /// Newest first.
    pub plays: Vec<Play>,
}

/// Reads an extracted Takeout folder (any level: `Takeout/`, the YouTube folder, or inside it).
pub fn read(dir: &Path) -> Result<Takeout> {
    let mut files = Vec::new();
    walk(dir, 0, &mut files)?;
    let mut takeout = Takeout::default();
    let mut titles: Vec<(String, String)> = Vec::new();
    let mut playlist_files = Vec::new();
    for path in files {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "csv" => {
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("cannot read {}", path.display()))?;
                let rows = csv(&text);
                let Some(header) = rows.first() else { continue };
                if header.iter().any(|h| h == "Song Title") {
                    takeout.likes.extend(library(&rows));
                } else if header.iter().any(|h| h == "Playlist Title (Original)") {
                    titles.extend(playlist_titles(&rows));
                } else if header.first().is_some_and(|h| h == "Video ID") {
                    playlist_files.push((path, rows));
                } else if let Some(at) = rows
                    .iter()
                    .position(|row| row.first().is_some_and(|c| c == "Video ID"))
                {
                    // The older format puts playlist metadata above the video list.
                    playlist_files.push((path, rows[at..].to_vec()));
                }
            }
            "html" => {
                let text = std::fs::read_to_string(&path)?;
                if text.contains("music.youtube.com/watch?v=") {
                    takeout.plays.extend(history_html(&text));
                }
            }
            "json" => {
                let text = std::fs::read_to_string(&path)?;
                if text.contains("music.youtube.com/watch?v=") {
                    takeout.plays.extend(history_json(&text)?);
                }
            }
            _ => {}
        }
    }
    for (path, rows) in playlist_files {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let stem = stem.strip_suffix("-videos").unwrap_or(stem);
        let title = titles
            .iter()
            .find(|(_, title)| sanitized(title) == stem)
            .map_or_else(|| stem.to_owned(), |(_, title)| title.clone());
        // Watch later holds YouTube videos saved for later, not music.
        if title == "Watch later" {
            continue;
        }
        let ids: Vec<String> = rows[1..]
            .iter()
            .filter_map(|row| row.first())
            .map(|id| id.trim().to_owned())
            .filter(|id| is_video_id(id))
            .collect();
        if !ids.is_empty() {
            takeout.playlists.push(Playlist { title, ids });
        }
    }
    takeout.plays.sort_by(|a, b| b.at.cmp(&a.at));
    if takeout.likes.is_empty() && takeout.playlists.is_empty() && takeout.plays.is_empty() {
        bail!("no YouTube Music data found in {}", dir.display());
    }
    Ok(takeout)
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() && depth < 4 {
            walk(&entry.path(), depth + 1, out)?;
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Takeout replaces characters a file name cannot hold with `_`.
fn sanitized(title: &str) -> String {
    title
        .chars()
        .map(|c| if "'\"/\\:*?<>|".contains(c) { '_' } else { c })
        .collect()
}

fn library(rows: &[Vec<String>]) -> Vec<Song> {
    let header = &rows[0];
    let col = |name: &str| header.iter().position(|h| h == name);
    let (id, title, album) = (col("Video ID"), col("Song Title"), col("Album Title"));
    let artists: Vec<usize> = header
        .iter()
        .enumerate()
        .filter(|(_, h)| h.starts_with("Artist Name"))
        .map(|(i, _)| i)
        .collect();
    rows[1..]
        .iter()
        .filter_map(|row| {
            let get = |i: Option<usize>| i.and_then(|i| row.get(i)).cloned().unwrap_or_default();
            // Takeout puts a space before ids that start with `-`, so a spreadsheet does not read them as formulas.
            let id = get(id).trim().to_owned();
            is_video_id(&id).then(|| Song {
                id,
                title: get(title),
                artist: artists
                    .iter()
                    .filter_map(|&i| row.get(i))
                    .filter(|a| !a.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
                album: get(album),
            })
        })
        .collect()
}

fn playlist_titles(rows: &[Vec<String>]) -> Vec<(String, String)> {
    let header = &rows[0];
    let id = header.iter().position(|h| h == "Playlist ID");
    let title = header.iter().position(|h| h == "Playlist Title (Original)");
    rows[1..]
        .iter()
        .filter_map(|row| Some((row.get(id?)?.clone(), row.get(title?)?.clone())))
        .filter(|(id, _)| !id.is_empty())
        .collect()
}

/// RFC 4180 rows: quoted fields may hold commas, quotes (doubled) and newlines.
fn csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                if row.iter().any(|f| !f.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                }
                row.clear();
            }
            (false, c) => field.push(c),
        }
    }
    row.push(field);
    if row.iter().any(|f| !f.is_empty()) {
        rows.push(row);
    }
    rows
}

fn history_html(text: &str) -> Vec<Play> {
    const LINK: &str = "<a href=\"https://music.youtube.com/watch?v=";
    let mut plays = Vec::new();
    for cell in text.split("<div class=\"outer-cell") {
        let Some(start) = cell.find(LINK) else {
            continue;
        };
        let rest = &cell[start + LINK.len()..];
        let Some(id) = rest.get(..11).filter(|id| is_video_id(id)) else {
            continue;
        };
        let Some((title, rest)) = rest
            .split_once("\">")
            .and_then(|(_, r)| r.split_once("</a><br>"))
        else {
            continue;
        };
        let (artist, rest) = match rest.strip_prefix("<a href=\"") {
            Some(r) => match r
                .split_once("\">")
                .and_then(|(_, r)| r.split_once("</a><br>"))
            {
                Some((artist, rest)) => (artist, rest),
                None => continue,
            },
            None => ("", rest),
        };
        let Some((when, _)) = rest.split_once("<br>") else {
            continue;
        };
        let Some(at) = parse_when(&unescape(when)) else {
            continue;
        };
        plays.push(Play {
            song: Song {
                id: id.to_owned(),
                title: unescape(title),
                artist: topic(&unescape(artist)),
                album: String::new(),
            },
            at,
        });
    }
    plays
}

fn history_json(text: &str) -> Result<Vec<Play>> {
    let items: Vec<serde_json::Value> = serde_json::from_str(text)?;
    Ok(items
        .iter()
        .filter_map(|item| {
            let url = item["titleUrl"].as_str()?;
            let id = url
                .split("watch?v=")
                .nth(1)?
                .get(..11)
                .filter(|id| is_video_id(id))?;
            let title = item["title"].as_str()?;
            let title = title.split_once(' ').map_or(title, |(_, t)| t);
            let artist = item["subtitles"][0]["name"].as_str().unwrap_or_default();
            let at = time::OffsetDateTime::parse(
                item["time"].as_str()?,
                &time::format_description::well_known::Rfc3339,
            )
            .ok()?;
            Some(Play {
                song: Song {
                    id: id.to_owned(),
                    title: title.to_owned(),
                    artist: topic(artist),
                    album: String::new(),
                },
                at: (at.unix_timestamp_nanos() / 1_000_000) as u64,
            })
        })
        .collect())
}

/// `Artist - Topic` is YouTube's auto-generated artist channel.
fn topic(channel: &str) -> String {
    channel
        .strip_suffix(" - Topic")
        .unwrap_or(channel)
        .to_owned()
}

fn unescape(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace(['\u{a0}', '\u{202f}'], " ")
}

/// `Nov 28, 2026, 10:16:39 PM EST` (English Takeout). Unknown zones count as UTC.
fn parse_when(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split([' ', ',']).filter(|p| !p.is_empty()).collect();
    let [month, day, year, clock, meridiem, zone, ..] = parts.as_slice() else {
        return None;
    };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS.iter().position(|m| m == month)? as u8 + 1;
    let mut hms = clock.split(':').map(|p| p.parse::<u8>().ok());
    let (mut hour, minute, second) = (hms.next()??, hms.next()??, hms.next()?.unwrap_or(0));
    match *meridiem {
        "AM" if hour == 12 => hour = 0,
        "PM" if hour != 12 => hour += 12,
        "AM" | "PM" => {}
        _ => return None,
    }
    let offsets: HashMap<&str, i64> = [
        ("UTC", 0),
        ("GMT", 0),
        ("EST", -5),
        ("EDT", -4),
        ("CST", -6),
        ("CDT", -5),
        ("MST", -7),
        ("MDT", -6),
        ("PST", -8),
        ("PDT", -7),
        ("JST", 9),
        ("KST", 9),
        ("CET", 1),
        ("CEST", 2),
    ]
    .into_iter()
    .collect();
    let date = time::Date::from_calendar_date(
        year.parse().ok()?,
        time::Month::try_from(month).ok()?,
        day.parse().ok()?,
    )
    .ok()?;
    let at = date.with_hms(hour, minute, second).ok()?.assume_utc();
    let seconds = at.unix_timestamp() - offsets.get(zone).copied().unwrap_or(0) * 3600;
    u64::try_from(seconds).ok().map(|s| s * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_reduced_takeout() {
        let dir = tempfile::tempdir().unwrap();
        let yt = dir.path().join("Takeout/YouTube and YouTube Music");
        std::fs::create_dir_all(yt.join("playlists")).unwrap();
        std::fs::create_dir_all(yt.join("history")).unwrap();
        std::fs::create_dir_all(yt.join("music (library and uploads)")).unwrap();
        std::fs::write(
            yt.join("music (library and uploads)/music library songs.csv"),
            "Video ID,Song Title,Album Title,Artist Name 1,Artist Name 2\nCb0JZhdmjtg,IRIS OUT,IRIS OUT,Kenshi Yonezu,\n -AvYfjmM7ww,Dash,Album,Someone,\n7tNoSD0cei4,\"Kiss, Me\",Album,Roy Bee,Julien\n",
        )
        .unwrap();
        std::fs::write(
            yt.join("playlists/playlists.csv"),
            "Playlist ID,Add new videos to top,Playlist Title (Original),Playlist Visibility\nPLa,False,I'm on speed,Public\nPLb,True,Watch later,Private\n\n\n",
        )
        .unwrap();
        std::fs::write(
            yt.join("playlists/I_m on speed-videos.csv"),
            "Video ID,Playlist Video Creation Timestamp\nhGM00mCW4lY,2026-09-04T03:42:42+00:00\n",
        )
        .unwrap();
        std::fs::write(
            yt.join("playlists/Watch later-videos.csv"),
            "Video ID,Playlist Video Creation Timestamp\ngE0oBIy6rMA,2026-11-28T01:25:25+00:00\n",
        )
        .unwrap();
        std::fs::write(
            yt.join("history/watch-history.html"),
            "<div class=\"outer-cell x\"><p class=\"mdl-typography--title\">YouTube Music<br></p></div><div class=\"content-cell\">Watched\u{a0}<a href=\"https://music.youtube.com/watch?v=hGM00mCW4lY\">La Promesa &amp; Co</a><br><a href=\"https://www.youtube.com/channel/UC\">Calva Louise - Topic</a><br>Nov 28, 2026, 10:16:39\u{202f}PM EST<br></div>\
             <div class=\"outer-cell x\"><p>YouTube<br></p><div>Watched\u{a0}<a href=\"https://www.youtube.com/watch?v=aaaaaaaaaaa\">Video</a><br>Nov 28, 2026, 1:00:00\u{202f}AM EST<br></div>",
        )
        .unwrap();
        let takeout = read(dir.path()).unwrap();
        assert_eq!(takeout.likes.len(), 3);
        assert_eq!(takeout.likes[1].id, "-AvYfjmM7ww");
        assert_eq!(takeout.likes[2].title, "Kiss, Me");
        assert_eq!(takeout.likes[2].artist, "Roy Bee, Julien");
        assert_eq!(
            takeout.playlists,
            vec![Playlist {
                title: "I'm on speed".into(),
                ids: vec!["hGM00mCW4lY".into()]
            }]
        );
        assert_eq!(takeout.plays.len(), 1);
        let play = &takeout.plays[0];
        assert_eq!(
            (play.song.title.as_str(), play.song.artist.as_str()),
            ("La Promesa & Co", "Calva Louise")
        );
        // 2026-11-28 22:16:39 EST = 2026-11-29 03:16:39 UTC
        assert_eq!(play.at, 1795922199000);
    }
}
