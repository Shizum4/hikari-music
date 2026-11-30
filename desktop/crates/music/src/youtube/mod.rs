pub mod account;
mod auth;
mod client;
mod genres;
mod lyrics;
mod playback;
mod radio;
mod segments;
mod subscriptions;
mod wire;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use ytmusic::YtMusic;

use crate::soundcloud::SoundCloudClient;
use crate::youtube::playback::Factory;

use crate::{
    Capabilities, InputSource, MusicProvider, ProviderSession, Shape, SignIn, UserProfile,
    credentials,
};
pub use client::YouTubeClient;
pub use lyrics::YouTubeLyrics;

const GUEST_ID: &str = "youtube-guest";

/// Asks for the proof-of-origin token the client needs. Every answer comes out of
/// `music::potoken`, which nothing fills since the webview minter went, so the client stays on
/// its cold start token.
struct Minter;

#[async_trait]
impl ytmusic::Minter for Minter {
    async fn mint(&self, binding: &str) -> Option<String> {
        crate::potoken::token(binding)
    }
}

/// YouTube Music. The app's session is always the guest one, so the Library stays the app's own;
/// a connected account (see `account`) only signs the requests its mode allows.
pub struct YouTubeProvider {
    player: PathBuf,
    soundcloud: Arc<SoundCloudClient>,
}

impl YouTubeProvider {
    pub fn new() -> Self {
        Self {
            player: credentials::dir("youtube").join("player.json"),
            soundcloud: Arc::new(SoundCloudClient::new()),
        }
    }

    pub fn with_soundcloud(mut self, client: Arc<SoundCloudClient>) -> Self {
        self.soundcloud = client;
        self
    }

    fn guest_session(&self) -> ProviderSession {
        let guest = Arc::new(
            YtMusic::anonymous()
                .cache_player(self.player.clone())
                .mint_po_tokens(Arc::new(Minter)),
        );
        // Downloads signs streams and downloads only; Full also reads and writes through it.
        // Import never leaves cookies behind, and nothing here writes in the other modes.
        let account = account::load().filter(|account| account.mode != account::AccountMode::Import);
        let (api, stream, owner) = match &account {
            Some(account) => {
                let signed = account.api(self.player.clone());
                match account.mode {
                    account::AccountMode::Full => (signed.clone(), signed, account.name.clone()),
                    _ => (guest, signed, String::new()),
                }
            }
            None => (guest.clone(), guest, String::new()),
        };
        ProviderSession {
            profile: UserProfile {
                id: GUEST_ID.to_string(),
                display_name: "YouTube Music".to_string(),
                avatar: None,
            },
            api: Arc::new(
                YouTubeClient::new(api)
                    .streaming_with(stream.clone())
                    .owned_by(owner)
                    .with_soundcloud(self.soundcloud.clone()),
            ),
            playback: Arc::new(Factory::new(stream, self.soundcloud.clone())),
            shape: Shape::Saved,
            authenticated: false,
            capabilities: Capabilities {
                playcounts: false,
                downloads: true,
                ..Capabilities::ALL
            },
        }
    }
}

impl Default for YouTubeProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MusicProvider for YouTubeProvider {
    fn name(&self) -> &'static str {
        "YouTube Music"
    }

    fn slug(&self) -> &'static str {
        "youtube"
    }

    fn reach(&self) -> Option<String> {
        Some("music.youtube.com".to_owned())
    }

    fn public_art(&self) -> bool {
        true
    }

    fn sign_in_options(&self) -> Vec<SignIn> {
        vec![SignIn::Anonymous]
    }

    // Always on: the guest session needs nothing stored, so the app starts on it by itself.
    fn stored(&self) -> bool {
        true
    }

    fn stored_guest(&self) -> bool {
        true
    }

    async fn restore(&self) -> Result<Option<ProviderSession>> {
        Ok(Some(self.guest_session()))
    }

    async fn sign_in(
        &self,
        method: SignIn,
        _prompt: crate::PromptSink,
        _input: InputSource,
    ) -> Result<ProviderSession> {
        match method {
            SignIn::Anonymous | SignIn::Default => Ok(self.guest_session()),
            _ => Err(anyhow::anyhow!("youtube is signed out only")),
        }
    }

    fn sign_out(&self) {}
}
