use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

mod audioscrobbler;
mod listenbrainz;
mod maloja;

const MIN_LENGTH: Duration = Duration::from_secs(30);
const FULL_PLAY: Duration = Duration::from_secs(240);

pub fn services() -> Vec<Arc<dyn Service>> {
    vec![
        Arc::new(audioscrobbler::LASTFM),
        Arc::new(audioscrobbler::LIBREFM),
        Arc::new(listenbrainz::ListenBrainz),
        Arc::new(maloja::Maloja),
    ]
}

#[derive(Clone, Debug)]
pub struct Play {
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub duration: Duration,
    pub at: SystemTime,
}

impl Play {
    pub fn earned(&self, played: Duration) -> bool {
        self.duration >= MIN_LENGTH
            && (played >= FULL_PLAY || played.as_secs_f64() * 2. >= self.duration.as_secs_f64())
    }

    pub fn timestamp(&self) -> i64 {
        let seconds = self
            .at
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        i64::try_from(seconds).unwrap_or(i64::MAX)
    }

    fn release(&self) -> Option<&str> {
        self.album.as_deref().filter(|album| !album.is_empty())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Browser,
    Keys,
    Token,
    Server,
}

#[derive(Clone, Debug)]
pub enum Secret {
    None,
    Keys { key: String, secret: String },
    Token(String),
    Server { url: String, key: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub secret: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub session: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub server: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub enabled: bool,
}

impl Account {
    pub fn linked(&self) -> bool {
        !self.session.is_empty()
    }
}

#[async_trait]
pub trait Service: Send + Sync {
    fn id(&self) -> &'static str;

    fn link(&self) -> Link;

    fn signup(&self) -> Option<&'static str> {
        None
    }

    async fn connect(&self, secret: Secret) -> Result<Account>;

    async fn now_playing(&self, account: &Account, play: &Play) -> Result<()> {
        let _ = (account, play);
        Ok(())
    }

    async fn scrobble(&self, account: &Account, plays: &[Play]) -> Result<()>;
}

fn http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    HTTP.get_or_init(reqwest::Client::new)
}
