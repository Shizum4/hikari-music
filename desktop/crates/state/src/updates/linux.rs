//! Linux self-update adapted from Shiori's shiori-core/src/selfupdate.rs.

use std::fs::{self, File};
use std::io::{self, Read, Seek as _};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use flate2::read::GzDecoder;
use reqwest::{Client, Response, Url, redirect};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncWrite, AsyncWriteExt as _};

use super::{Highlight, Release, VERSION};

const FEED: &str =
    "https://gist.githubusercontent.com/Shizum4/4b2644feace011a640e749450235ad33/raw/latest.json";
const RELEASES: &str = "https://github.com/Shizum4/hikari-music-updates/releases";
const BINARY: &str = "hikari-music";
const BACKUP: &str = "hikari-music.bak";
const MAX_FEED: u64 = 64 * 1024;
const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
const MAX_BINARY: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feed {
    version: String,
    version_code: Option<u64>,
    linux: Option<LinuxAsset>,
    #[serde(default)]
    highlights: Vec<Highlight>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct LinuxAsset {
    url: String,
    sha256: String,
}

/// The supported, currently running installation, including its identity before any download.
#[derive(Clone)]
pub(super) struct Installation {
    target: PathBuf,
    device: u64,
    inode: u64,
}

impl Installation {
    pub(super) fn running() -> Option<Self> {
        let bin = dirs::home_dir()?.join(".local/bin");
        let exe = std::env::current_exe().ok()?;
        let running = fs::metadata("/proc/self/exe").ok()?;
        Self::identify(&bin, &exe, &running).ok()
    }

    /// The installation when a newer build was installed under this process while it ran
    /// (`install-linux.sh` replaces the file), so the window can offer a restart into it.
    pub(super) fn replaced() -> Option<Self> {
        let bin = dirs::home_dir()?.join(".local/bin");
        let exe = std::env::current_exe().ok()?;
        let exe = PathBuf::from(exe.to_str()?.strip_suffix(" (deleted)")?);
        let installed = fs::metadata(&exe).ok()?;
        Self::identify(&bin, &exe, &installed).ok()
    }

    fn identify(bin: &Path, exe: &Path, running: &fs::Metadata) -> Result<Self> {
        let target = bin.canonicalize()?.join(BINARY);
        ensure!(exe == target, "running from source");
        let install = Self {
            target,
            device: running.dev(),
            inode: running.ino(),
        };
        install.verify_current()?;
        Ok(install)
    }

    fn verify_current(&self) -> Result<()> {
        let current = fs::symlink_metadata(&self.target)?;
        ensure!(
            current.is_file()
                && current.permissions().mode() & 0o111 != 0
                && current.dev() == self.device
                && current.ino() == self.inode,
            "the running binary no longer matches the installation"
        );
        Ok(())
    }

    pub(super) fn has_backup(&self) -> bool {
        fs::symlink_metadata(self.target.with_file_name(BACKUP))
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }

    pub(super) async fn install(self, release: Release) -> Result<bool> {
        let archive = download(&release.linux).await?;
        tokio::task::spawn_blocking(move || {
            self.apply(archive)?;
            Ok(restart_hub())
        })
        .await?
    }

    pub(super) fn rollback(&self) -> Result<bool> {
        self.restore_backup()?;
        Ok(restart_hub())
    }

    fn restore_backup(&self) -> Result<()> {
        self.swap(|staging| {
            ensure!(self.has_backup(), "there is no executable backup");
            let previous = self.target.with_file_name(BACKUP);
            // A hard link keeps the backup available even after its name is replaced by swap().
            fs::hard_link(previous, staging)?;
            validate_elf(File::open(staging)?)
        })
    }

    pub(super) fn target(&self) -> PathBuf {
        self.target.clone()
    }

    fn apply(&self, archive: impl Read) -> Result<()> {
        self.swap(|staging| {
            let mut file = File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .open(staging)?;
            extract_binary(archive, &mut file)?;
            file.rewind()?;
            validate_elf(&mut file)?;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
            file.sync_all()?;
            Ok(())
        })
    }

    /// Stage on the same filesystem, pin the old inode, then atomically replace the live name.
    fn swap(&self, stage: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let bin = self
            .target
            .parent()
            .context("installation has no directory")?;
        let dir = File::open(bin)?;
        dir.try_lock()
            .context("another update is using the installation directory")?;
        self.verify_current()?;

        let temp = tempfile::tempdir_in(bin)?;
        let staged = temp.path().join(BINARY);
        stage(&staged)?;
        self.verify_current()?;
        let previous = temp.path().join(BACKUP);
        fs::hard_link(&self.target, &previous)?;
        fs::rename(previous, self.target.with_file_name(BACKUP))?;
        dir.sync_all()?;
        fs::rename(staged, &self.target)?;
        if let Err(error) = dir.sync_all() {
            log::warn!("updates: cannot sync the installation directory: {error}");
        }
        Ok(())
    }
}

/// The newer release, if any, and the highlights of the release running now (empty unless the
/// feed still describes it), which Home shows once as What's new.
pub(super) async fn latest() -> Result<(Option<Release>, Vec<Highlight>)> {
    let response = client(Duration::from_secs(15), redirect::Policy::none())?
        .get(FEED)
        .send()
        .await?;
    let mut body = Vec::new();
    receive(response, &mut body, MAX_FEED).await?;
    parse_feed(&body, VERSION)
}

fn parse_feed(body: &[u8], running: &str) -> Result<(Option<Release>, Vec<Highlight>)> {
    let feed: Feed = serde_json::from_slice(body).context("invalid update feed")?;
    let offered = version_code(&feed.version)?;
    if offered == 0 && feed.version_code.is_none() && feed.linux.is_none() {
        // The publisher seeds the gist with {"version":"0.0.0"}.
        return Ok((None, Vec::new()));
    }
    ensure!(
        feed.version_code == Some(offered),
        "inconsistent update version code"
    );

    let version = feed.version;
    let linux = feed.linux.context("the release has no Linux build")?;
    let url = format!("{RELEASES}/download/v{version}/hikari-music-linux-{version}.tar.gz");
    ensure!(linux.url == url, "invalid Linux release URL");
    ensure!(
        linux.sha256.len() == 64 && linux.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid Linux release checksum"
    );

    let current = version_code(running.trim())?;
    if offered <= current {
        let highlights = match offered == current {
            true => feed.highlights,
            false => Vec::new(),
        };
        return Ok((None, highlights));
    }
    let page = format!("{RELEASES}/tag/v{version}");
    Ok((
        Some(Release {
            version,
            page,
            linux,
            highlights: feed.highlights,
        }),
        Vec::new(),
    ))
}

/// Match the publisher's canonical x.y.z and Android versionCode without accepting overflow.
fn version_code(version: &str) -> Result<u64> {
    let parts: Vec<_> = version.split('.').collect();
    let [major, minor, patch] = parts.as_slice() else {
        anyhow::bail!("invalid release version");
    };
    let parse = |part: &str| -> Result<u64> {
        ensure!(
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0')),
            "invalid release version"
        );
        Ok(part.parse()?)
    };
    let (major, minor, patch) = (parse(major)?, parse(minor)?, parse(patch)?);
    ensure!(
        major <= 2100 && minor < 1000 && patch < 1000,
        "release version out of range"
    );
    let code = major * 1_000_000 + minor * 1000 + patch;
    ensure!(code <= 2_100_000_000, "release version code out of range");
    Ok(code)
}

fn client(timeout: Duration, redirect: redirect::Policy) -> Result<Client> {
    Ok(Client::builder()
        .user_agent(format!("hikari-music/{}", VERSION.trim()))
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .redirect(redirect)
        .build()?)
}

fn allowed_asset_redirect(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        )
}

async fn download(asset: &LinuxAsset) -> Result<File> {
    let policy = redirect::Policy::custom(|attempt| {
        if attempt.previous().len() == 1 && allowed_asset_redirect(attempt.url()) {
            attempt.follow()
        } else {
            attempt.error("unexpected release asset redirect")
        }
    });
    let response = client(Duration::from_secs(300), policy)?
        .get(&asset.url)
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    save_asset(response, &asset.sha256).await
}

async fn save_asset(response: Response, checksum: &str) -> Result<File> {
    let file = tokio::task::spawn_blocking(tempfile::tempfile).await??;
    let mut file = tokio::fs::File::from_std(file);
    let digest = receive(response, &mut file, MAX_ARCHIVE).await?;
    ensure!(
        format!("{:x}", digest.finalize()).eq_ignore_ascii_case(checksum),
        "download does not match its checksum"
    );
    file.flush().await?;
    let mut file = file.into_std().await;
    file.rewind()?;
    Ok(file)
}

/// Stream the body through the size limit and hash every byte written to the destination.
async fn receive(
    mut response: Response,
    output: &mut (impl AsyncWrite + Unpin),
    limit: u64,
) -> Result<Sha256> {
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "unexpected HTTP status {}",
        response.status()
    );
    ensure!(
        response.content_length().is_none_or(|len| len <= limit),
        "update response exceeds its size limit"
    );

    let mut remaining = limit;
    let mut digest = Sha256::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        ensure!(
            chunk.len() as u64 <= remaining,
            "update response exceeds its size limit"
        );
        output.write_all(&chunk).await?;
        digest.update(&chunk);
        remaining -= chunk.len() as u64;
    }
    Ok(digest)
}

fn extract_binary(compressed: impl Read, file: &mut File) -> Result<()> {
    // Read entry data only. The archive never chooses any extraction destination.
    let mut decoded = GzDecoder::new(compressed).take(MAX_UNPACKED + 1);
    let mut archive = tar::Archive::new(&mut decoded);
    let mut found = false;
    for entry in archive.entries()?.raw(true) {
        let mut entry = entry?;
        let path = entry.path()?;
        ensure!(
            !path.as_os_str().is_empty()
                && path
                    .components()
                    .all(|part| matches!(part, Component::Normal(_))),
            "unsafe update archive path"
        );
        let kind = entry.header().entry_type();
        ensure!(
            kind.is_file() || kind.is_dir(),
            "unexpected update archive entry type"
        );
        if entry.path_bytes().as_ref() == BINARY.as_bytes() {
            ensure!(!found && kind.is_file(), "ambiguous update binary");
            ensure!(
                entry.size() <= MAX_BINARY,
                "update binary exceeds its size limit"
            );
            ensure!(
                io::copy(&mut entry, file)? == entry.size(),
                "incomplete update binary"
            );
            found = true;
        }
    }
    // Finish the gzip stream to verify its trailer and enforce the decompressed size limit.
    io::copy(&mut decoded, &mut io::sink())?;
    ensure!(
        decoded.limit() > 0 && found,
        "oversized archive or missing update binary"
    );
    Ok(())
}

fn validate_elf(mut file: impl Read) -> Result<()> {
    let mut header = [0; 64];
    file.read_exact(&mut header)
        .context("incomplete Linux executable")?;
    let machine = match std::env::consts::ARCH {
        "x86_64" => 62,
        "aarch64" => 183,
        _ => anyhow::bail!("unsupported Linux update architecture"),
    };
    ensure!(
        header.starts_with(b"\x7fELF\x02\x01\x01")
            && matches!(u16::from_le_bytes([header[16], header[17]]), 2 | 3)
            && u16::from_le_bytes([header[18], header[19]]) == machine,
        "update is not a Linux executable for this architecture"
    );
    Ok(())
}

fn restart_hub() -> bool {
    match Command::new("systemctl")
        .args(["--user", "try-restart", "hikari-music-hub"])
        .output()
    {
        Ok(result) if result.status.success() => true,
        Ok(result) => {
            log::warn!(
                "updates: cannot restart hikari-music-hub: {}",
                String::from_utf8_lossy(&result.stderr).trim()
            );
            false
        }
        Err(error) => {
            log::warn!("updates: cannot run systemctl: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use serde_json::json;
    use std::os::unix::fs::symlink;

    #[test]
    fn validates_publisher_feed_and_ignores_older_versions() {
        let encode = |value: serde_json::Value| value.to_string().into_bytes();
        let body = json!({
            "version": "0.2.0",
            "versionCode": 2000,
            "url": "android-only",
            "notes": "Release notes",
            "linux": {
                "url": format!("{RELEASES}/download/v0.2.0/hikari-music-linux-0.2.0.tar.gz"),
                "sha256": "A5".repeat(32),
            }
        });
        assert_eq!(
            parse_feed(&encode(body.clone()), "0.1.99\n")
                .unwrap()
                .0
                .unwrap()
                .version,
            "0.2.0"
        );
        for current in ["0.2.0", "1.0.0"] {
            assert!(
                parse_feed(&encode(body.clone()), current)
                    .unwrap()
                    .0
                    .is_none()
            );
        }
        assert!(
            parse_feed(br#"{"version":"0.0.0"}"#, "0.1.0")
                .unwrap()
                .0
                .is_none()
        );
        let mut noted = body.clone();
        noted["highlights"] = json!([{"icon": "sync", "title": "T", "text": "X"}]);
        let (offered, running) = parse_feed(&encode(noted.clone()), "0.2.0").unwrap();
        assert!(offered.is_none());
        assert_eq!(running[0].title, "T");
        let (offered, running) = parse_feed(&encode(noted), "0.1.0").unwrap();
        assert_eq!(offered.unwrap().highlights.len(), 1);
        assert!(running.is_empty());

        for (key, bad) in [
            ("version", json!("0.2.0.1")),
            ("version", json!("0.02.0")),
            ("version", json!("18446744073709551615.1.0")),
            ("version", json!("0.1.1000")),
            ("versionCode", json!(2001)),
            ("linux", json!(null)),
        ] {
            let mut invalid = body.clone();
            invalid[key] = bad;
            assert!(parse_feed(&encode(invalid), "0.1.0").is_err());
        }
        for (key, bad) in [
            ("url", "https://github.com.evil.invalid/update".to_owned()),
            (
                "url",
                format!("{RELEASES}/download/v0.2.0/hikari-music-linux-0.2.0.tar.gz?other=1"),
            ),
            ("sha256", "z".repeat(64)),
            ("sha256", "aa".to_owned()),
        ] {
            let mut invalid = body.clone();
            invalid["linux"][key] = json!(bad);
            assert!(parse_feed(&encode(invalid), "0.1.0").is_err());
        }
    }

    #[test]
    fn refuses_untrusted_redirects() {
        for url in [
            "http://release-assets.githubusercontent.com/file",
            "https://release-assets.githubusercontent.com.evil.invalid/file",
            "https://release-assets.githubusercontent.com:8443/file",
            "https://test@release-assets.githubusercontent.com/file",
            "https://127.0.0.1/file",
        ] {
            assert!(!allowed_asset_redirect(&Url::parse(url).unwrap()));
        }
        assert!(allowed_asset_redirect(
            &Url::parse("https://release-assets.githubusercontent.com/file?signature=x").unwrap()
        ));
    }

    async fn response(headers: &str, body: &[u8]) -> Response {
        use std::io::Write as _;
        use std::os::unix::net::UnixListener;

        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("http.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let headers = headers.to_owned();
        let body = body.to_vec();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            stream.write_all(headers.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        let response = Client::builder()
            .unix_socket(socket)
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
            .get("http://hikari-music.test")
            .send()
            .await
            .unwrap();
        server.join().unwrap();
        response
    }

    #[tokio::test]
    async fn rejects_failed_statuses_and_oversized_bodies() {
        let headers = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";

        let mut output = Vec::new();
        receive(response(headers, b"1234").await, &mut output, 4)
            .await
            .unwrap();
        assert_eq!(output, b"1234");

        for (headers, body) in [
            (headers, &b"12345"[..]),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n",
                &b"12345"[..],
            ),
            (
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
                &b""[..],
            ),
        ] {
            let mut output = Vec::new();
            assert!(
                receive(response(headers, body).await, &mut output, 4)
                    .await
                    .is_err()
            );
            assert!(output.len() <= 4);
        }
    }

    fn elf(marker: u8) -> Vec<u8> {
        let mut bytes = vec![0; 65];
        bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        bytes[16] = 3;
        bytes[18] = if cfg!(target_arch = "aarch64") {
            183
        } else {
            62
        };
        bytes[64] = marker;
        bytes
    }

    fn archive(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for (path, kind, bytes) in entries {
            let mut header = tar::Header::new_gnu();
            // Assign the raw name so the fixture can represent paths the safe writer rejects.
            header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
            header.set_entry_type(*kind);
            header.set_mode(0o755);
            header.set_size(bytes.len() as u64);
            header.set_cksum();
            tar.append(&header, *bytes).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn fixture(bin: &Path, bytes: &[u8]) -> Installation {
        let target = bin.join(BINARY);
        fs::write(&target, bytes).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        Installation::identify(bin, &target, &fs::metadata(&target).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn stages_verified_binary_and_can_restore_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let old = elf(b'A');
        let new = elf(b'B');
        let installed = fixture(dir.path(), &old);
        let running = File::open(&installed.target).unwrap();
        let bytes = archive(&[
            ("icons/", tar::EntryType::Directory, b""),
            ("icons/icon.png", tar::EntryType::Regular, b"ignored"),
            (BINARY, tar::EntryType::Regular, &new),
        ]);
        let headers = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
        assert!(
            save_asset(response(headers, &bytes).await, &"0".repeat(64))
                .await
                .is_err()
        );
        assert_eq!(fs::read(&installed.target).unwrap(), old);
        let checksum = format!("{:X}", Sha256::digest(&bytes));
        let verified = save_asset(response(headers, &bytes).await, &checksum)
            .await
            .unwrap();
        installed.apply(verified).unwrap();
        assert_eq!(fs::read(&installed.target).unwrap(), new);
        assert_eq!(fs::read(dir.path().join(BACKUP)).unwrap(), old);
        assert_eq!(
            fs::metadata(&installed.target).unwrap().mode() & 0o777,
            0o755
        );
        assert!(!dir.path().join("icons").exists());
        assert!(
            installed.apply(bytes.as_slice()).is_err(),
            "old process must restart first"
        );
        assert_eq!(
            running.bytes().collect::<io::Result<Vec<_>>>().unwrap(),
            old
        );

        let updated = Installation::identify(
            dir.path(),
            &installed.target,
            &fs::metadata(&installed.target).unwrap(),
        )
        .unwrap();
        // Exercise rollback's mutation without reaching the real hub.
        updated.restore_backup().unwrap();
        assert_eq!(fs::read(&updated.target).unwrap(), old);
        assert_eq!(fs::read(dir.path().join(BACKUP)).unwrap(), new);
    }

    #[test]
    fn rejects_bad_archives_without_mutating_target_or_backup() {
        let dir = tempfile::tempdir().unwrap();
        let old = elf(b'A');
        let new = elf(b'B');
        let mut wrong_arch = elf(b'C');
        wrong_arch[18] = 0;
        let installed = fixture(dir.path(), &old);
        let backup = dir.path().join(BACKUP);
        fs::write(&backup, b"previous backup").unwrap();

        let binary = (BINARY, tar::EntryType::Regular, new.as_slice());
        let mut truncated = archive(&[binary]);
        truncated.truncate(truncated.len() - 3);
        for bad in [
            archive(&[]),
            archive(&[binary, binary]),
            archive(&[binary, ("../escape", tar::EntryType::Regular, b"x")]),
            archive(&[binary, ("/escape", tar::EntryType::Regular, b"x")]),
            archive(&[binary, ("icon", tar::EntryType::Symlink, b"")]),
            archive(&[(BINARY, tar::EntryType::Directory, b"")]),
            archive(&[(BINARY, tar::EntryType::Regular, b"not an ELF")]),
            archive(&[(BINARY, tar::EntryType::Regular, &wrong_arch)]),
            truncated,
        ] {
            assert!(installed.apply(bad.as_slice()).is_err());
            assert_eq!(fs::read(&installed.target).unwrap(), old);
            assert_eq!(fs::read(&backup).unwrap(), b"previous backup");
        }
    }

    #[test]
    fn refuses_source_paths_symlinks_and_concurrent_swaps() {
        let dir = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        let built = fixture(source.path(), &elf(b'S'));
        let running = fs::metadata(&built.target).unwrap();
        assert!(Installation::identify(dir.path(), &built.target, &running).is_err());

        let target = dir.path().join(BINARY);
        symlink(&built.target, &target).unwrap();
        assert!(Installation::identify(dir.path(), &target, &running).is_err());
        fs::remove_file(&target).unwrap();

        let installed = fixture(dir.path(), &elf(b'I'));
        let lock = File::open(dir.path()).unwrap();
        lock.try_lock().unwrap();
        assert!(
            installed
                .swap(|_| panic!("must not stage while locked"))
                .is_err()
        );
    }
}
