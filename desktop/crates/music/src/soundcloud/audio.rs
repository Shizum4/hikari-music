// SPDX-License-Identifier: GPL-3.0-only

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use bytes::Bytes;
use reqwest::{Response, Url};
use serde::Deserialize;

use super::SoundCloudClient;
use super::http::{Host, Http, body, checked};
use crate::downloads::Download;
use crate::stream::{Plain, Source, Stream};

const AUDIO_LIMIT: usize = 128 * 1024 * 1024;
const PART_LIMIT: usize = 4 * 1024 * 1024;
const MANIFEST_LIMIT: usize = 512 * 1024;
const MAX_SEGMENTS: usize = 1024;
const AUDIO_DEADLINE: Duration = Duration::from_secs(300);

#[derive(Deserialize)]
struct Location {
    url: String,
}

pub(super) struct Audio {
    http: Arc<Http>,
    input: Input,
    remaining: usize,
    deadline: tokio::time::Instant,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

enum Input {
    Progressive(Response),
    Segments(VecDeque<Url>),
}

impl Source for Audio {
    async fn chunk(&mut self) -> Result<Option<Bytes>> {
        let next = tokio::time::timeout_at(self.deadline, async {
            match &mut self.input {
                Input::Progressive(response) => response
                    .chunk()
                    .await
                    .map_err(|error| anyhow::Error::from(error.without_url())),
                Input::Segments(parts) => {
                    let Some(url) = parts.pop_front() else {
                        return Ok(None);
                    };
                    let response = self
                        .http
                        .get(url, Host::Audio, Duration::from_secs(12))
                        .await?;
                    Ok(Some(
                        body(checked(response)?, PART_LIMIT.min(self.remaining)).await?,
                    ))
                }
            }
        })
        .await
        .context("SoundCloud audio transfer timed out")??;
        if let Some(bytes) = &next {
            ensure!(
                bytes.len() <= self.remaining,
                "SoundCloud audio is too large"
            );
            self.remaining -= bytes.len();
        }
        Ok(next)
    }
}

impl SoundCloudClient {
    async fn open_audio(&self, id: &str) -> Result<(Audio, &'static str, Duration)> {
        tokio::time::timeout(Duration::from_secs(45), self.prepare_audio(id))
            .await
            .context("SoundCloud audio setup timed out")?
    }

    async fn prepare_audio(&self, id: &str) -> Result<(Audio, &'static str, Duration)> {
        let permit = self.audio_slots.clone().acquire_owned().await?;
        let raw = self.raw_track(id).await?;
        let track = raw
            .track()
            .context("SoundCloud track has no full public stream")?;
        // Audio endpoints may need a per-track, signed-out token returned in the public metadata.
        let auth = raw.track_authorization.as_deref();
        let params = auth.map(|value| [("track_authorization", value)]);
        let mut last_error = None;
        for format in raw.formats().into_iter().take(3) {
            let attempt = async {
                let location: Location = self
                    .http
                    .api_url(
                        format.url,
                        params.as_ref().map_or(&[], |params| &params[..]),
                    )
                    .await?;
                let url = Host::Audio.parse(&location.url)?;
                let timeout = if format.hls {
                    Duration::from_secs(12)
                } else {
                    AUDIO_DEADLINE
                };
                let reply = checked(self.http.get(url, Host::Audio, timeout).await?)?;
                if format.hls {
                    let base = reply.url().clone();
                    let playlist = body(reply, MANIFEST_LIMIT).await?;
                    return Ok(Input::Segments(segments(
                        &base,
                        std::str::from_utf8(&playlist)?,
                        track.duration,
                    )?));
                }
                ensure!(
                    reply
                        .content_length()
                        .is_none_or(|size| size <= AUDIO_LIMIT as u64),
                    "SoundCloud audio is too large"
                );
                Ok(Input::Progressive(reply))
            }
            .await;
            match attempt {
                Ok(input) => {
                    return Ok((
                        Audio {
                            http: self.http.clone(),
                            input,
                            remaining: AUDIO_LIMIT,
                            deadline: tokio::time::Instant::now() + AUDIO_DEADLINE,
                            _permit: permit,
                        },
                        format.extension,
                        track.duration,
                    ));
                }
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("no supported SoundCloud audio stream")))
    }

    pub(super) async fn fetch_download(
        &self,
        id: &str,
        progress: &crate::downloads::Progress<'_>,
    ) -> Result<Download> {
        let (mut source, extension, _) = self.open_audio(id).await?;
        let total = match &source.input {
            Input::Progressive(response) => response.content_length(),
            Input::Segments(_) => None,
        };
        let mut bytes = Vec::new();
        while let Some(chunk) = source.chunk().await? {
            bytes.extend_from_slice(&chunk);
            progress(bytes.len() as u64, total);
        }
        progress(bytes.len() as u64, Some(bytes.len() as u64));
        ensure!(!bytes.is_empty(), "SoundCloud returned empty audio");
        Ok(Download { bytes, extension })
    }
}

// The web service's unencrypted AAC VOD uses one fMP4 init followed by ordered fMP4 fragments.
fn segments(base: &Url, playlist: &str, expected: Duration) -> Result<VecDeque<Url>> {
    let mut lines = playlist
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    ensure!(
        lines.next() == Some("#EXTM3U"),
        "invalid SoundCloud audio manifest"
    );
    let mut parts = VecDeque::new();
    let mut ended = false;
    let mut duration = 0.0;
    let mut next_time = None;
    for line in lines {
        ensure!(!ended, "data after end of SoundCloud audio manifest");
        if let Some(init) = line.strip_prefix("#EXT-X-MAP:URI=\"") {
            ensure!(
                parts.is_empty() && next_time.is_none(),
                "unexpected SoundCloud audio init"
            );
            let uri = init
                .strip_suffix('"')
                .context("unsupported SoundCloud audio init")?;
            ensure!(!uri.contains('"'), "unsupported SoundCloud audio init");
            parts.push_back(part(base, uri)?);
        } else if let Some(info) = line.strip_prefix("#EXTINF:") {
            ensure!(
                !parts.is_empty() && next_time.is_none(),
                "unexpected SoundCloud audio segment"
            );
            let seconds = info.split(',').next().unwrap_or_default().parse::<f64>()?;
            ensure!(
                seconds.is_finite() && seconds > 0.0,
                "invalid SoundCloud segment duration"
            );
            next_time = Some(seconds);
        } else if line == "#EXT-X-ENDLIST" {
            ended = true;
        } else if line.starts_with("#EXT-X-KEY")
            || line.starts_with("#EXT-X-SESSION-KEY")
            || line.starts_with("#EXT-X-BYTERANGE")
            || line.starts_with("#EXT-X-DISCONTINUITY")
            || line.starts_with("#EXT-X-STREAM-INF")
        {
            bail!("unsupported SoundCloud audio manifest");
        } else if !line.starts_with('#') {
            duration += next_time
                .take()
                .context("missing SoundCloud segment duration")?;
            ensure!(
                parts.len() <= MAX_SEGMENTS,
                "too many SoundCloud audio segments"
            );
            parts.push_back(part(base, line)?);
        }
    }
    ensure!(
        ended && next_time.is_none() && parts.len() > 1,
        "incomplete SoundCloud audio manifest"
    );
    ensure!(
        (duration - expected.as_secs_f64()).abs() <= 2.0,
        "SoundCloud manifest is not full-length"
    );
    Ok(parts)
}

fn part(base: &Url, name: &str) -> Result<Url> {
    let url = base.join(name).context("invalid SoundCloud audio part")?;
    Host::Audio.check(&url)?;
    Ok(url)
}

impl SoundCloudClient {
    pub(crate) async fn start_stream(&self, id: &str) -> Result<(Stream, &'static str, Duration)> {
        let (source, extension, duration) = self.open_audio(id).await?;
        let total = match &source.input {
            Input::Progressive(response) => response.content_length(),
            Input::Segments(_) => None,
        };
        let stream = tokio::time::timeout(
            Duration::from_secs(18),
            Stream::pulling(source, total, Plain).primed(),
        )
        .await
        .context("SoundCloud preroll timed out")??;
        Ok((stream, extension, duration))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_full_fmp4_vod_but_rejects_external_parts_and_truncation() {
        let base =
            Url::parse("https://playback.media-streaming.soundcloud.cloud/vod/list.m3u8").unwrap();
        let playlist =
            "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:10.0,\npart.m4s\n#EXT-X-ENDLIST\n";
        let expected = Duration::from_secs(10);
        assert_eq!(segments(&base, playlist, expected).unwrap().len(), 2);
        assert!(segments(&base, playlist, Duration::from_secs(60)).is_err());
        assert!(
            segments(
                &base,
                &playlist.replace("part.m4s", "//127.0.0.1/part.m4s"),
                expected
            )
            .is_err()
        );
        assert!(
            segments(
                &base,
                &playlist.replace("#EXTINF", "#EXT-X-KEY:METHOD=AES-128\n#EXTINF"),
                expected
            )
            .is_err()
        );
        assert!(segments(&base, &playlist.replace("#EXT-X-ENDLIST", ""), expected).is_err());
    }
}
