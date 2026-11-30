use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, RenderImage};
use image::{Frame, RgbaImage};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;

use crate::{Io, Sonora};

const WIDTH: u32 = 480;
const HEIGHT: u32 = 270;
const FRAME_PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 12);
const FRAME_BYTES: usize = (WIDTH * HEIGHT * 4) as usize;

/// Frames from an optional FFmpeg process. Dropping the receiver stops the decoder.
pub struct VideoFrames(mpsc::Receiver<Arc<RenderImage>>);

impl VideoFrames {
    pub fn start(track: music::Track, position: Duration, cx: &App) -> Option<Self> {
        let client = Sonora::global(cx).session.read(cx).client()?;
        let (sender, receiver) = mpsc::channel(1);
        let started = Instant::now();
        Io::global(cx).spawn(async move {
            let source = tokio::select! {
                result = tokio::time::timeout(Duration::from_secs(8), client.music_video(&track)) => result,
                _ = sender.closed() => return,
            };
            if let Ok(Ok(Some(url))) = source {
                let _ = decode(url, position, started, &sender).await;
            }
        });
        Some(Self(receiver))
    }

    pub async fn next(&mut self) -> Option<Arc<RenderImage>> {
        self.0.recv().await
    }
}

/// Emits a bounded video-only stream. The existing player remains the audio and clock source.
async fn decode(
    url: String,
    position: Duration,
    started: Instant,
    sender: &mpsc::Sender<Arc<RenderImage>>,
) -> anyhow::Result<()> {
    let mut child = tokio::process::Command::new("ffmpeg")
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .args(["-nostdin", "-loglevel", "error", "-rw_timeout", "8000000", "-protocol_whitelist", "https,tls,tcp", "-ss"])
        .arg(format!("{:.3}", position.as_secs_f64()))
        .arg("-i")
        .arg(url)
        .args([
            "-an", "-sn", "-dn", "-filter_threads", "1", "-vf",
            "fps=12,scale=480:270:force_original_aspect_ratio=decrease,pad=480:270:(ow-iw)/2:(oh-ih)/2",
            "-threads:v", "1", "-pix_fmt", "bgra", "-f", "rawvideo", "pipe:1",
        ])
        .spawn()?;
    let Some(mut stdout) = child.stdout.take() else {
        return Ok(());
    };
    let mut presentation = started;
    loop {
        let mut bytes = vec![0; FRAME_BYTES];
        tokio::select! {
            result = stdout.read_exact(&mut bytes) => { result?; }
            _ = sender.closed() => return Ok(()),
        }
        let frame_time = presentation;
        presentation += FRAME_PERIOD;
        if presentation < Instant::now() {
            continue;
        }
        tokio::select! {
            () = tokio::time::sleep_until(frame_time.into()) => {}
            _ = sender.closed() => return Ok(()),
        }
        let Some(frame) = RgbaImage::from_raw(WIDTH, HEIGHT, bytes) else {
            return Ok(());
        };
        let frame = Arc::new(RenderImage::new(vec![Frame::new(frame)]));
        if sender.send(frame).await.is_err() {
            return Ok(());
        }
    }
}
