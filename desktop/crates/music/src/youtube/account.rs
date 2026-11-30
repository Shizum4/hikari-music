//! The optional YouTube Music account, kept apart from the app's own (virtual, synced) Library.
//!
//! Three uses, picked by the user:
//! - `Import`: read the account's library once into the Library, then forget the cookies.
//! - `Downloads`: the cookies sign only stream and download requests, which YouTube bot-checks
//!   less when signed in. Nothing is ever written to the account.
//! - `Full`: the account also serves Home and search, and likes or playlist edits made in this
//!   app go to it.
//!
//! The cookie header lives only in `account.json` (mode 0600) in the provider's cache folder,
//! never in a log, the sync documents or settings.

use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use ytmusic::YtMusic;

use super::{Minter, YouTubeClient, auth};
use crate::{Album, MusicApi as _, Playlist, SavedArtist, Track, credentials};

/// How often a signed-in client asks Google for fresh cookies, like an open YouTube tab.
const ROTATION: Duration = Duration::from_secs(10 * 60);
const ROTATION_CHECK: Duration = Duration::from_secs(60);
/// The likes list and the podcast episodes list are not playlists to copy.
const NOT_PLAYLISTS: [&str; 2] = ["LM", "SE"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountMode {
    Import,
    Downloads,
    Full,
}

impl AccountMode {
    pub fn id(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Downloads => "downloads",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    cookies: String,
    authuser: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page_id: Option<String>,
    pub mode: AccountMode,
    pub name: String,
}

impl std::fmt::Debug for Account {
    // never print the cookies
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("mode", &self.mode)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// The account's library as read for an import.
#[derive(Default)]
pub struct AccountLibrary {
    /// Newest like first, as YouTube Music lists them.
    pub likes: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<SavedArtist>,
    pub playlists: Vec<(Playlist, Vec<Track>)>,
}

fn dir() -> PathBuf {
    credentials::dir("youtube")
}

fn file() -> PathBuf {
    dir().join("account.json")
}

fn rotated() -> PathBuf {
    dir().join("account-cookies.json")
}

/// The stored account, if one is connected.
pub fn load() -> Option<Account> {
    let body = std::fs::read(file()).ok()?;
    serde_json::from_slice(&body)
        .inspect_err(|error| log::warn!("youtube: unreadable account file: {error}"))
        .ok()
}

/// Forgets the account: its cookies and the rotated copy ytmusic keeps.
pub fn forget() {
    credentials::remove(&file());
    credentials::remove(&rotated());
}

fn save(account: &Account) -> Result<()> {
    credentials::write(&file(), &serde_json::to_vec(account)?)
}

/// Checks a pasted Cookie header against Google and stores the first account it signs in.
pub async fn connect(raw: &str, mode: AccountMode) -> Result<Account> {
    let cookies = auth::header(raw)?;
    let identities = YtMusic::with_cookies(&cookies)
        .as_user(0)
        .identities()
        .await
        .context("Google did not accept these cookies")?;
    // shortcut: the first identity of authuser 0; a brand-account picker is for when someone asks
    let identity = identities
        .into_iter()
        .next()
        .context("these cookies name no YouTube account")?;
    credentials::remove(&rotated());
    let account = Account {
        cookies,
        authuser: 0,
        page_id: identity.page_id,
        mode,
        name: identity.profile.name,
    };
    save(&account)?;
    Ok(account)
}

/// Changes what the stored account is used for.
pub fn set_mode(mode: AccountMode) -> Result<()> {
    let mut account = load().context("no YouTube account is connected")?;
    account.mode = mode;
    save(&account)
}

impl Account {
    /// A signed-in ytmusic client. Google rotates the cookies; ytmusic writes them back to its
    /// own store, which wins over the pasted header from then on.
    pub(super) fn api(&self, player: PathBuf) -> Arc<YtMusic> {
        let api = YtMusic::with_cookies(self.cookies.as_str()).as_user(self.authuser);
        let api = match &self.page_id {
            Some(page) => api.as_page(page.as_str()),
            None => api,
        };
        let api = Arc::new(
            api.persist_cookies(rotated())
                .cache_player(player)
                .mint_po_tokens(Arc::new(Minter)),
        );
        keep_fresh(Arc::downgrade(&api));
        api
    }

    /// Reads the account's likes, saved albums, subscriptions and playlists with their songs.
    /// Parts that fail are logged and left empty, so one refused list does not stop the rest.
    pub async fn library(&self) -> Result<AccountLibrary> {
        let player = dir().join("player.json");
        let client = YouTubeClient::new(self.api(player)).owned_by(self.name.clone());
        let (likes, albums, artists, playlists) = tokio::join!(
            client.saved_tracks(),
            client.saved_albums(),
            client.saved_artists(),
            client.playlists(),
        );
        let likes = likes.context("cannot read the account's liked songs")?;
        let part = |name: &str, error: anyhow::Error| {
            log::warn!("youtube: cannot read the account's {name}: {error:#}")
        };
        let mut library = AccountLibrary {
            likes,
            albums: albums.unwrap_or_else(|error| {
                part("albums", error);
                Vec::new()
            }),
            artists: artists.unwrap_or_else(|error| {
                part("artists", error);
                Vec::new()
            }),
            playlists: Vec::new(),
        };
        for playlist in playlists.unwrap_or_else(|error| {
            part("playlists", error);
            Vec::new()
        }) {
            if NOT_PLAYLISTS.contains(&playlist.id.as_str()) {
                continue;
            }
            match client.playlist_tracks(&playlist.id).await {
                Ok(tracks) => library.playlists.push((playlist, tracks)),
                Err(error) => part("playlist", error),
            }
        }
        Ok(library)
    }
}

/// Rotates the session cookies every `ROTATION` of wall-clock time while the client lives.
fn keep_fresh(api: Weak<YtMusic>) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    runtime.spawn(async move {
        let mut rotated = SystemTime::now();
        loop {
            tokio::time::sleep(ROTATION_CHECK).await;
            let Some(api) = api.upgrade() else {
                return;
            };
            if rotated.elapsed().is_ok_and(|elapsed| elapsed < ROTATION) {
                continue;
            }
            if let Err(error) = api.rotate_cookies().await {
                log::warn!("youtube: cannot rotate the account cookies: {error:#}");
            }
            rotated = SystemTime::now();
        }
    });
}
