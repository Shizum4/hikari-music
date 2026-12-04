pub mod auth;

mod albums;
mod artists;
mod client;
mod collection;
mod collection2;
mod fallback;
mod lyrics;
mod pathfinder;
mod pb;
mod playback;
mod playlists;
mod profiles;
mod radio;
mod search;
mod sink;
mod wire;

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use futures::StreamExt as _;

use crate::spotify::playback::Factory;
use crate::{
    Capabilities, MusicApi, MusicProvider, ProviderSession, Shape, SignInFailure,
    SignInProblem,
};

pub use auth::AuthConfig;
pub use client::LibrespotClient;
pub use lyrics::SpotifyLyrics;

pub fn is_track_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Imports from the active account, or opens a temporary, read-only Spotify sign-in.
pub async fn import_library(
    spotify: Option<Arc<dyn MusicApi>>,
) -> Result<(crate::youtube::account::AccountLibrary, usize)> {
    if let Some(client) = spotify {
        return copy_library(client.as_ref()).await;
    }
    let session = auth::login(&AuthConfig::from_env(), Arc::new(|_| {}), false).await?;
    let result = copy_library(&LibrespotClient::new(session.clone())).await;
    session.shutdown();
    result
}

/// Copies liked songs and playlists as portable Hikari matches, with a count of omissions.
async fn copy_library(
    spotify: &dyn MusicApi,
) -> Result<(crate::youtube::account::AccountLibrary, usize)> {
    let youtube = crate::youtube::YouTubeProvider::new()
        .restore()
        .await?
        .expect("YouTube provides an anonymous session")
        .api;
    let (mut likes, lists) = tokio::try_join!(spotify.saved_tracks(), spotify.playlists())?;
    let mut skipped = 0;
    let mut playlists = Vec::new();
    for mut list in lists {
        match spotify.playlist_tracks(&list.id).await {
            Ok(tracks) => {
                list.id = format!("spotify:playlist:{}", list.id);
                playlists.push((list, tracks));
            }
            Err(error) => {
                log::warn!("spotify import: cannot read playlist: {error:#}");
                skipped += 1;
            }
        }
    }

    let unique: HashMap<_, _> = likes
        .iter()
        .chain(playlists.iter().flat_map(|(_, tracks)| tracks))
        .filter_map(|track| track.id.as_deref().map(|id| (id.to_owned(), track.clone())))
        .collect();
    let matches: HashMap<_, _> = futures::stream::iter(unique)
        .map(|(id, song)| {
            let youtube = youtube.clone();
            async move {
                let candidates = youtube
                    .search(&format!("{} {}", song.name, song.artists))
                    .await;
                match candidates {
                    Ok(tracks) => tracks
                        .into_iter()
                        .find(|track| search::same_recording(&song, track))
                        .map(|track| (id, track)),
                    Err(error) => {
                        log::debug!("spotify import: cannot look up a recording: {error:#}");
                        None
                    }
                }
            }
        })
        .buffer_unordered(6)
        .filter_map(std::future::ready)
        .collect()
        .await;
    skipped += apply_matches(&mut likes, &matches);
    for (_, tracks) in &mut playlists {
        skipped += apply_matches(tracks, &matches);
    }
    playlists.retain(|(_, tracks)| !tracks.is_empty());
    Ok((
        crate::youtube::account::AccountLibrary {
            likes,
            playlists,
            ..Default::default()
        },
        skipped,
    ))
}

/// Replaces Spotify IDs with matched tracks and counts entries without a match.
fn apply_matches(tracks: &mut Vec<crate::Track>, matches: &HashMap<String, crate::Track>) -> usize {
    let before = tracks.len();
    tracks.retain_mut(|track| {
        let Some(matched) = track.id.as_ref().and_then(|id| matches.get(id)) else {
            return false;
        };
        *track = matched.clone();
        true
    });
    before - tracks.len()
}

pub struct SpotifyProvider {
    config: AuthConfig,
}

impl SpotifyProvider {
    pub fn new(config: AuthConfig) -> Self {
        Self { config }
    }

    pub fn from_env() -> Self {
        Self::new(AuthConfig::from_env())
    }

    fn drop_free(&self, error: anyhow::Error) -> anyhow::Error {
        if matches!(
            error.downcast_ref::<SignInFailure>(),
            Some(SignInFailure(SignInProblem::Premium))
        ) {
            auth::forget(&self.config);
        }
        error
    }

    async fn session(&self, client: LibrespotClient) -> Result<ProviderSession> {
        let profile = client.profile().await?;
        let fallback = crate::youtube::YouTubeProvider::new()
            .restore()
            .await?
            .expect("YouTube provides an anonymous session");
        let playback = Arc::new(fallback::Factory(
            Arc::new(Factory::new(client.session().clone())),
            fallback.playback,
        ));
        Ok(ProviderSession {
            profile,
            api: Arc::new(client.with_fallback(fallback.api)),
            playback,
            shape: Shape::Saved,
            authenticated: true,
            capabilities: Capabilities {
                pins: true,
                ..Capabilities::ALL
            },
        })
    }
}

#[async_trait]
impl MusicProvider for SpotifyProvider {
    fn name(&self) -> &'static str {
        "Spotify"
    }

    fn slug(&self) -> &'static str {
        "spotify"
    }

    fn reach(&self) -> Option<String> {
        Some("apresolve.spotify.com".to_owned())
    }

    fn public_art(&self) -> bool {
        true
    }

    fn sign_in_options(&self) -> Vec<crate::SignIn> {
        vec![crate::SignIn::Default]
    }

    fn abandon(&self) {
        auth::release(&self.config);
    }

    fn stored(&self) -> bool {
        self.config.file().exists()
    }

    async fn restore(&self) -> Result<Option<ProviderSession>> {
        let Some(session) = auth::restore(&self.config)
            .await
            .map_err(|error| self.drop_free(error))?
        else {
            return Ok(None);
        };
        self.session(LibrespotClient::new(session)).await.map(Some)
    }

    async fn sign_in(
        &self,
        _method: crate::SignIn,
        prompt: crate::PromptSink,
        _input: crate::InputSource,
    ) -> Result<ProviderSession> {
        let session = auth::login(&self.config, prompt, true)
            .await
            .map_err(|error| self.drop_free(error))?;
        let provider = self.session(LibrespotClient::new(session.clone())).await?;
        auth::remember(&self.config, &session)?;
        Ok(provider)
    }

    fn sign_out(&self) {
        auth::forget(&self.config);
    }
}
