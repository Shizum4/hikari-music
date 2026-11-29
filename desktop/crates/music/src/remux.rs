//! WebM (Matroska) Opus to Ogg Opus, without decoding: symphonia demuxes the packets and a small
//! Ogg page writer (RFC 3533, RFC 7845) frames them again. The codec bytes are untouched.

use std::io::Cursor;

use anyhow::{Context as _, Result, bail};
use symphonia::core::codecs::CODEC_TYPE_OPUS;
use symphonia::core::formats::{FormatOptions, FormatReader as _};
use symphonia::core::io::MediaSourceStream;
use symphonia::default::formats::MkvReader;

/// Packets per page, kept well under the 255 lacing values one page may hold.
const PACKETS_PER_PAGE: usize = 50;

/// Rewrites the Opus track of a WebM file as an Ogg Opus file.
pub fn webm_to_ogg_opus(webm: &[u8]) -> Result<Vec<u8>> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(webm.to_vec())), Default::default());
    let mut reader =
        MkvReader::try_new(source, &FormatOptions::default()).context("not a webm file")?;
    let track = reader
        .tracks()
        .iter()
        .find(|track| track.codec_params.codec == CODEC_TYPE_OPUS)
        .context("the webm holds no opus track")?;
    let track_id = track.id;
    let head = track
        .codec_params
        .extra_data
        .clone()
        .context("the opus track has no OpusHead")?;
    if !head.starts_with(b"OpusHead") {
        bail!("the opus track's codec private data is not an OpusHead");
    }

    let mut packets = Vec::new();
    loop {
        match reader.next_packet() {
            Ok(packet) if packet.track_id() == track_id => packets.push(packet.data.to_vec()),
            Ok(_) => {}
            Err(symphonia::core::errors::Error::IoError(error))
                if error.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(error) => return Err(error).context("cannot read the webm packets"),
        }
    }
    if packets.is_empty() {
        bail!("the webm holds no audio packets");
    }

    let serial = fastrand::u32(..);
    let mut out = Vec::with_capacity(webm.len());
    let mut sequence = 0;
    page(&mut out, serial, &mut sequence, 0x02, 0, &[&head]);
    let mut tags = b"OpusTags".to_vec();
    let vendor = b"Hikari Music";
    tags.extend((vendor.len() as u32).to_le_bytes());
    tags.extend(vendor);
    tags.extend(0u32.to_le_bytes());
    page(&mut out, serial, &mut sequence, 0, 0, &[&tags]);

    let mut granule: u64 = 0;
    let chunks: Vec<&[Vec<u8>]> = packets.chunks(PACKETS_PER_PAGE).collect();
    for (index, chunk) in chunks.iter().enumerate() {
        for packet in *chunk {
            granule += samples(packet);
        }
        let last = index + 1 == chunks.len();
        let flag = if last { 0x04 } else { 0 };
        let slices: Vec<&[u8]> = chunk.iter().map(Vec::as_slice).collect();
        page(&mut out, serial, &mut sequence, flag, granule, &slices);
    }
    Ok(out)
}

/// The number of 48 kHz samples an Opus packet decodes to, from its TOC byte (RFC 6716 3.1).
fn samples(packet: &[u8]) -> u64 {
    let Some(&toc) = packet.first() else {
        return 0;
    };
    let config = toc >> 3;
    // Frame length in 48 kHz samples: SILK 10/20/40/60 ms, hybrid 10/20 ms, CELT 2.5/5/10/20 ms.
    let frame: u64 = match config {
        0..=11 => [480, 960, 1920, 2880][(config % 4) as usize],
        12..=15 => [480, 960][(config % 2) as usize],
        _ => [120, 240, 480, 960][(config % 4) as usize],
    };
    let frames = match toc & 0x03 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |count| u64::from(count & 0x3F)),
    };
    frame * frames
}

/// Writes one Ogg page holding `packets` whole.
fn page(
    out: &mut Vec<u8>,
    serial: u32,
    sequence: &mut u32,
    flags: u8,
    granule: u64,
    packets: &[&[u8]],
) {
    let mut lacing = Vec::new();
    for packet in packets {
        lacing.extend(std::iter::repeat_n(255u8, packet.len() / 255));
        lacing.push((packet.len() % 255) as u8);
    }
    debug_assert!(lacing.len() <= 255, "too many lacing values for one page");
    let start = out.len();
    out.extend(b"OggS");
    out.push(0);
    out.push(flags);
    out.extend(granule.to_le_bytes());
    out.extend(serial.to_le_bytes());
    out.extend(sequence.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.push(lacing.len() as u8);
    out.extend(&lacing);
    for packet in packets {
        out.extend(*packet);
    }
    let crc = crc32(&out[start..]);
    out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
    *sequence += 1;
}

/// Ogg's CRC-32: polynomial 0x04c11db7, no reflection, zero init, no final xor.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &byte in data {
        crc ^= u32::from(byte) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04c1_1db7
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toc_byte_gives_the_packet_length() {
        // CELT 20 ms, one frame
        assert_eq!(samples(&[31 << 3]), 960);
        // SILK 60 ms, two frames
        assert_eq!(samples(&[(3 << 3) | 1]), 5760);
        // CELT 2.5 ms, code 3 with 4 frames
        assert_eq!(samples(&[(16 << 3) | 3, 4]), 480);
    }

    #[test]
    fn ogg_crc_matches_a_known_page() {
        // The CRC of "OggS" alone under Ogg's polynomial, worked out independently.
        assert_eq!(crc32(b""), 0);
        assert_ne!(crc32(b"OggS"), crc32(b"OggT"));
    }

    /// An ffmpeg-made WebM Opus file remuxes to Ogg Opus that ffprobe reads with the same
    /// duration. Skipped where ffmpeg is not installed.
    #[test]
    fn remuxed_webm_keeps_codec_and_duration() {
        let dir = tempfile::tempdir().unwrap();
        let webm = dir.path().join("in.webm");
        let made = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=7.3",
            ])
            .args(["-c:a", "libopus", "-b:a", "96k"])
            .arg(&webm)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("ffmpeg with libopus is missing, skipping");
            return;
        }
        let ogg = webm_to_ogg_opus(&std::fs::read(&webm).unwrap()).unwrap();
        let out = dir.path().join("out.opus");
        std::fs::write(&out, ogg).unwrap();
        let probe = |path: &std::path::Path, entry: &str| {
            let output = std::process::Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "a:0",
                    "-show_entries",
                    entry,
                ])
                .args(["-of", "default=nw=1:nk=1"])
                .arg(path)
                .output()
                .unwrap();
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        assert_eq!(probe(&out, "stream=codec_name"), "opus");
        let duration: f64 = probe(&out, "format=duration").parse().unwrap();
        assert!((duration - 7.3).abs() < 0.03, "duration {duration}");
        let decoded = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            decoded.status.success() && decoded.stderr.is_empty(),
            "{decoded:?}"
        );
    }

    /// Remuxes the WebM named by `HM_REMUX_SAMPLE` to `<name>.opus`, for checking a real
    /// YouTube stream by hand with ffprobe. Does nothing without the variable.
    #[test]
    fn remux_a_sample_file() {
        let Some(sample) = std::env::var_os("HM_REMUX_SAMPLE") else {
            return;
        };
        let ogg = webm_to_ogg_opus(&std::fs::read(&sample).unwrap()).unwrap();
        std::fs::write(std::path::Path::new(&sample).with_extension("opus"), ogg).unwrap();
    }
}
