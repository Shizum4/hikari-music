// SPDX-License-Identifier: GPL-3.0-only

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use bytes::Bytes;
use reqwest::{Client, Response, StatusCode, Url};
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;

const API: &str = "https://api-v2.soundcloud.com/";
const SITE: &str = "https://soundcloud.com/";
const METADATA_LIMIT: usize = 4 * 1024 * 1024;
const SCRIPT_LIMIT: usize = 8 * 1024 * 1024;
const REFRESH_COOLDOWN: Duration = Duration::from_secs(30);
const MAX_URL: usize = 8192;

#[derive(Clone, Copy)]
pub(super) enum Host {
    Link,
    Script,
    Api,
    Audio,
    Art,
}

impl Host {
    pub(super) fn parse(self, input: &str) -> Result<Url> {
        ensure!(input.len() <= MAX_URL, "SoundCloud URL is too long");
        let url = Url::parse(input).context("invalid SoundCloud URL")?;
        self.check(&url)?;
        Ok(url)
    }

    pub(super) fn check(self, url: &Url) -> Result<()> {
        let host = url.host_str().unwrap_or_default();
        let allowed = match self {
            Self::Link => matches!(
                host,
                "soundcloud.com"
                    | "www.soundcloud.com"
                    | "m.soundcloud.com"
                    | "on.soundcloud.com"
                    | "soundcloud.app.goo.gl"
            ),
            Self::Script => host == "a-v2.sndcdn.com",
            Self::Api => host == "api-v2.soundcloud.com",
            Self::Audio => matches!(
                host,
                "playback.media-streaming.soundcloud.cloud"
                    | "cf-media.sndcdn.com"
                    | "cf-hls-media.sndcdn.com"
                    | "ec-media.sndcdn.com"
                    | "ec-hls-media.sndcdn.com"
            ),
            Self::Art => matches!(
                host,
                "i1.sndcdn.com" | "i2.sndcdn.com" | "i3.sndcdn.com" | "i4.sndcdn.com"
            ),
        };
        ensure!(
            allowed
                && url.scheme() == "https"
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && url.as_str().len() <= MAX_URL,
            "untrusted SoundCloud URL"
        );
        // SoundCloud uses "preview" in the CDN path for cut-down objects.
        if matches!(self, Self::Audio) {
            ensure!(
                !url.path().to_ascii_lowercase().contains("preview"),
                "SoundCloud preview"
            );
        }
        Ok(())
    }
}

pub(super) fn is_public_link(input: &str) -> bool {
    Host::Link.parse(input).is_ok()
}

#[derive(Default)]
struct Key {
    value: Option<String>,
    last_attempt: Option<Instant>,
}

pub(super) struct Http {
    client: Result<Client, reqwest::Error>,
    key: Mutex<Key>,
}

impl Http {
    pub(super) fn new() -> Self {
        Self {
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(10))
                .user_agent("Mozilla/5.0")
                .build(),
            key: Mutex::default(),
        }
    }

    pub(super) async fn get(
        &self,
        mut url: Url,
        host: Host,
        timeout: Duration,
    ) -> Result<Response> {
        let client = self
            .client
            .as_ref()
            .map_err(|_| anyhow::anyhow!("cannot initialize SoundCloud HTTP client"))?;
        for step in 0..=4 {
            host.check(&url)?;
            let response = client
                .get(url.clone())
                .timeout(timeout)
                .send()
                .await
                .map_err(reqwest::Error::without_url)?;
            if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }
            ensure!(step < 4, "too many SoundCloud redirects");
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .context("missing SoundCloud redirect location")?
                .to_str()?;
            ensure!(location.len() <= MAX_URL, "SoundCloud redirect is too long");
            url = url.join(location).context("invalid SoundCloud redirect")?;
        }
        unreachable!()
    }

    pub(super) async fn canonical_link(&self, input: &str) -> Result<Url> {
        let mut url = Host::Link.parse(input)?;
        url.set_query(None);
        url.set_fragment(None);
        if matches!(
            url.host_str(),
            Some("on.soundcloud.com" | "soundcloud.app.goo.gl")
        ) {
            url = checked(self.get(url, Host::Link, Duration::from_secs(10)).await?)?
                .url()
                .clone();
            ensure!(
                !matches!(
                    url.host_str(),
                    Some("on.soundcloud.com" | "soundcloud.app.goo.gl")
                ),
                "SoundCloud short link has no public target"
            );
        }
        url.set_query(None);
        url.set_fragment(None);
        Ok(url)
    }

    pub(super) async fn api<T: DeserializeOwned>(
        &self,
        path: &str,
        pairs: &[(&str, &str)],
    ) -> Result<T> {
        self.api_url(Url::parse(API)?.join(path)?, pairs).await
    }

    pub(super) async fn api_url<T: DeserializeOwned>(
        &self,
        url: Url,
        pairs: &[(&str, &str)],
    ) -> Result<T> {
        Host::Api.check(&url)?;
        let mut id = self.client_id(None).await?;
        for attempt in 0..2 {
            let mut endpoint = url.clone();
            endpoint
                .query_pairs_mut()
                .extend_pairs(pairs.iter().copied())
                .append_pair("client_id", &id);
            let response = self
                .get(endpoint, Host::Api, Duration::from_secs(10))
                .await?;
            if attempt == 0
                && matches!(
                    response.status(),
                    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
                )
            {
                id = self.client_id(Some(&id)).await?;
                continue;
            }
            let body = body(checked(response)?, METADATA_LIMIT).await?;
            return serde_json::from_slice(&body).context("invalid SoundCloud API response");
        }
        unreachable!()
    }

    async fn client_id(&self, rejected: Option<&str>) -> Result<String> {
        let mut key = self.key.lock().await;
        if let Some(value) = &key.value
            && Some(value.as_str()) != rejected
        {
            return Ok(value.clone());
        }
        ensure!(
            key.last_attempt
                .is_none_or(|attempt| attempt.elapsed() >= REFRESH_COOLDOWN),
            "SoundCloud client ID refresh is cooling down"
        );
        key.value = None;
        key.last_attempt = Some(Instant::now());
        let value = tokio::time::timeout(Duration::from_secs(20), self.discover_client_id())
            .await
            .context("SoundCloud client ID discovery timed out")??;
        key.value = Some(value.clone());
        if rejected.is_none() {
            // A freshly discovered key may already have rotated. Allow one immediate refresh.
            key.last_attempt = None;
        }
        Ok(value)
    }

    async fn discover_client_id(&self) -> Result<String> {
        let response = self
            .get(Url::parse(SITE)?, Host::Link, Duration::from_secs(8))
            .await?;
        let page = body(checked(response)?, METADATA_LIMIT).await?;
        let page = String::from_utf8_lossy(&page);
        let scripts: Vec<_> = page
            .split("<script")
            .filter_map(|tag| {
                let (attributes, _) = tag.split_once('>')?;
                attributes.split_ascii_whitespace().find_map(|attr| {
                    let src = attr.strip_prefix("src=")?;
                    let quote = src.chars().next()?;
                    matches!(quote, '\'' | '"').then_some(())?;
                    let url = Host::Script
                        .parse(src.get(1..)?.strip_suffix(quote)?)
                        .ok()?;
                    url.path().ends_with(".js").then_some(url)
                })
            })
            .collect();
        for url in scripts.into_iter().rev().take(12) {
            let Ok(response) = self
                .get(url, Host::Script, Duration::from_secs(5))
                .await
                .and_then(checked)
            else {
                continue;
            };
            if let Ok(script) = body(response, SCRIPT_LIMIT).await
                && let Some(id) = extract_key(&String::from_utf8_lossy(&script))
            {
                return Ok(id.to_owned());
            }
        }
        bail!("SoundCloud client ID was absent from the public scripts")
    }
}

fn extract_key(script: &str) -> Option<&str> {
    script.match_indices("client_id").find_map(|(index, key)| {
        let rest = script[index + key.len()..].trim_start();
        let rest = rest
            .strip_prefix('"')
            .or_else(|| rest.strip_prefix('\''))
            .unwrap_or(rest);
        let rest = rest.trim_start().strip_prefix(':')?.trim_start();
        let quote = rest.chars().next()?;
        matches!(quote, '\'' | '"').then_some(())?;
        let (id, _) = rest[1..].split_once(quote)?;
        (id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(id)
    })
}

pub(super) fn checked(response: Response) -> Result<Response> {
    ensure!(
        response.status() == StatusCode::OK,
        "SoundCloud returned HTTP {}",
        response.status()
    );
    Ok(response)
}

pub(super) async fn body(mut response: Response, limit: usize) -> Result<Bytes> {
    ensure!(
        response
            .content_length()
            .is_none_or(|size| size <= limit as u64),
        "SoundCloud reply is too large"
    );
    let mut bytes = bytes::BytesMut::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        ensure!(
            chunk.len() <= limit - bytes.len(),
            "SoundCloud reply is too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes.freeze())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_known_hosts_without_credentials_and_ports() {
        assert!(is_public_link("https://on.soundcloud.com/abc"));
        for url in [
            "http://soundcloud.com/a/b",
            "https://soundcloud.com.evil.test/a/b",
            "https://user@soundcloud.com/a/b",
            "https://soundcloud.com:444/a/b",
            "https://soundcloud.com@127.0.0.1/a/b",
            "https://i1.sndcdn.com/a/b",
        ] {
            assert!(!is_public_link(url), "{url}");
        }
        assert!(
            Host::Audio
                .parse("https://cf-media.sndcdn.com/preview/123")
                .is_err()
        );
    }

    #[test]
    fn extracts_only_well_formed_web_client_ids() {
        let id = "Abcdef0123456789Abcdef0123456789ZZ";
        assert_eq!(
            extract_key(&format!(r#"client_id:"bad"; "client_id": "{id}""#)),
            Some(id)
        );
        assert_eq!(
            extract_key(r#"client_id:"0000000000000000000000000000000!""#),
            None
        );
    }
}
