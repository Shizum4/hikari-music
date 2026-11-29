use crate::Destination;

const SCHEME: &str = "spotify:";
const HOST: &str = "open.spotify.com";
const REGION: &str = "intl-";

pub fn destination(link: &str) -> Option<Destination> {
    let link = link.trim();
    match link.strip_prefix(SCHEME) {
        Some(rest) => from_uri(rest),
        None => youtube_destination(link).or_else(|| from_url(link)),
    }
}

pub fn youtube_destination(link: &str) -> Option<Destination> {
    let (scheme, rest) = link.trim().split_once("://")?;
    if !matches!(scheme, "https" | "http") {
        return None;
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = path.split('#').next()?;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    match (host, path) {
        ("music.youtube.com", "") => Some(Destination::Home),
        ("music.youtube.com" | "youtube.com" | "m.youtube.com", "playlist") => {
            let id = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("list="))?;
            valid_youtube_id(id).then(|| Destination::Playlist(id.to_owned().into()))
        }
        ("music.youtube.com", path) => {
            let id = path.strip_prefix("browse/")?;
            if !valid_youtube_id(id) {
                return None;
            }
            match id {
                id if id.starts_with("MPRE") => Some(Destination::Album(id.to_owned().into())),
                id if id.starts_with("UC") => Some(Destination::Artist(id.to_owned().into())),
                id if id.starts_with("VL") && id.len() > 2 => {
                    Some(Destination::Playlist(id[2..].to_owned().into()))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn valid_youtube_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn from_uri(rest: &str) -> Option<Destination> {
    let mut parts = rest.split(':');
    match parts.next()? {
        "user" => {
            let user = parts.next()?;
            match (parts.next(), parts.next()) {
                (Some(kind), Some(id)) => route(kind, id),
                _ => route("user", user),
            }
        }
        kind => route(kind, parts.next()?),
    }
}

fn from_url(link: &str) -> Option<Destination> {
    let rest = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .unwrap_or(link);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let rest = rest.strip_prefix(HOST)?.strip_prefix('/')?;

    let mut parts = rest.split('/').filter(|part| !part.is_empty());
    let kind = match parts.next()? {
        region if region.starts_with(REGION) => parts.next()?,
        kind => kind,
    };
    route(kind, parts.next()?)
}

fn route(kind: &str, id: &str) -> Option<Destination> {
    let id = id.split(['?', '#']).next().filter(|id| !id.is_empty())?;
    match kind {
        "track" => Some(Destination::Song(id.to_owned().into())),
        "album" => Some(Destination::Album(id.to_owned().into())),
        "playlist" => Some(Destination::Playlist(id.to_owned().into())),
        "artist" => Some(Destination::Artist(id.to_owned().into())),
        "user" => Some(Destination::User(id.to_owned().into())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_youtube_music_collections() {
        assert_eq!(
            youtube_destination("https://music.youtube.com/playlist?si=x&list=PL123"),
            Some(Destination::Playlist("PL123".into()))
        );
        assert_eq!(
            youtube_destination("https://music.youtube.com/browse/MPREb_example"),
            Some(Destination::Album("MPREb_example".into()))
        );
        assert_eq!(
            youtube_destination("https://music.youtube.com/browse/VLPL123"),
            Some(Destination::Playlist("PL123".into()))
        );
        assert_eq!(
            youtube_destination("https://music.youtube.com@other.test/playlist?list=PL123"),
            None
        );
    }

    #[test]
    fn reads_every_uri_kind() {
        assert_eq!(
            destination("spotify:track:6rqhFgbbKwnb9MLmUQDhG6"),
            Some(Destination::Song("6rqhFgbbKwnb9MLmUQDhG6".into()))
        );
        assert_eq!(
            destination("spotify:album:1DFixLWuPkv3KT3TnV35m3"),
            Some(Destination::Album("1DFixLWuPkv3KT3TnV35m3".into()))
        );
        assert_eq!(
            destination("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"),
            Some(Destination::Playlist("37i9dQZF1DXcBWIGoYBM5M".into()))
        );
        assert_eq!(
            destination("spotify:artist:0TnOYISbd1XYRBk9myaseg"),
            Some(Destination::Artist("0TnOYISbd1XYRBk9myaseg".into()))
        );
    }

    #[test]
    fn reads_web_links() {
        assert_eq!(
            destination("https://open.spotify.com/track/6rqhFgbbKwnb9MLmUQDhG6"),
            Some(Destination::Song("6rqhFgbbKwnb9MLmUQDhG6".into()))
        );
        assert_eq!(
            destination("http://www.open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3/"),
            Some(Destination::Album("1DFixLWuPkv3KT3TnV35m3".into()))
        );
    }

    #[test]
    fn drops_the_share_query() {
        assert_eq!(
            destination("https://open.spotify.com/track/6rqhFgbbKwnb9MLmUQDhG6?si=abc123"),
            Some(Destination::Song("6rqhFgbbKwnb9MLmUQDhG6".into()))
        );
    }

    #[test]
    fn skips_the_locale_segment() {
        assert_eq!(
            destination("https://open.spotify.com/intl-de/artist/0TnOYISbd1XYRBk9myaseg"),
            Some(Destination::Artist("0TnOYISbd1XYRBk9myaseg".into()))
        );
    }

    #[test]
    fn reads_the_legacy_user_playlist_uri() {
        assert_eq!(
            destination("spotify:user:spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"),
            Some(Destination::Playlist("37i9dQZF1DXcBWIGoYBM5M".into()))
        );
    }

    #[test]
    fn refuses_what_it_cannot_route() {
        assert_eq!(destination("spotify:show:4rOoJ6Egrf8K2IrywzwOMk"), None);
        assert_eq!(destination("spotify:track:"), None);
        assert_eq!(destination("spotify:track"), None);
        assert_eq!(destination("https://example.com/track/abc"), None);
        assert_eq!(destination("nonsense"), None);
        assert_eq!(destination(""), None);
    }
}
