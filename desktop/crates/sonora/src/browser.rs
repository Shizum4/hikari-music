use std::process::Command;

use anyhow::{Context as _, Result, bail};
use reqwest::Url;

const DESKTOP_ID: &str = "hikari-music.desktop";

/// Separate external HTTPS links before starting the player or contacting its instance socket.
pub fn forward_external(args: Vec<String>) -> Result<Option<Vec<String>>> {
    let mut player_args = Vec::with_capacity(args.len());
    let mut forwarded = false;
    for arg in args {
        if is_external_https(&arg) {
            open(&arg)?;
            forwarded = true;
        } else {
            player_args.push(arg);
        }
    }
    Ok((!forwarded || !player_args.is_empty()).then_some(player_args))
}

fn is_external_https(arg: &str) -> bool {
    let Ok(url) = Url::parse(arg) else {
        return false;
    };
    url.scheme() == "https"
        && url.has_host()
        && state::youtube_video_id(arg).is_none()
        && router::youtube_destination(arg).is_none()
        && crate::spotify::supported_link(arg).is_none()
        && !music::soundcloud::is_public_link(arg)
}

fn open(url: &str) -> Result<()> {
    let previous = dirs::config_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join("hikari-music/https-browser")).ok());
    let https = default_handler("https");
    let http = default_handler("http");
    for candidate in [previous.as_deref(), http.as_deref()].into_iter().flatten() {
        if let Some(id) = browser_id(candidate)
            && Command::new("gtk-launch")
                .args([id, url])
                .status()
                .is_ok_and(|status| status.success())
        {
            return Ok(());
        }
    }
    // xdg-open consults the current https association, so it can only be used off-handler.
    if https.as_deref().and_then(browser_id).is_some()
        && Command::new("xdg-open")
            .arg(url)
            .status()
            .context("could not start the system browser")?
            .success()
    {
        return Ok(());
    }
    bail!("no browser is available to open the link");
}

fn default_handler(scheme: &str) -> Option<String> {
    let output = Command::new("xdg-mime")
        .args(["query", "default", &format!("x-scheme-handler/{scheme}")])
        .output()
        .ok()?;
    output.status.success().then_some(())?;
    String::from_utf8(output.stdout).ok()
}

fn browser_id(value: &str) -> Option<&str> {
    let id = value.trim();
    (id.ends_with(".desktop")
        && id != DESKTOP_ID
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)))
    .then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_only_external_https_links() {
        assert!(is_external_https("https://example.org/page?argument=1"));
        assert!(!is_external_https("https://youtu.be/dQw4w9WgXcQ"));
        assert!(!is_external_https("file:///tmp/song.opus"));
    }

    #[test]
    fn accepts_browser_desktop_ids_and_excludes_the_player() {
        assert_eq!(
            browser_id("org.mozilla.firefox.desktop\n"),
            Some("org.mozilla.firefox.desktop")
        );
        assert_eq!(browser_id(DESKTOP_ID), None);
        assert_eq!(browser_id("../firefox.desktop"), None);
        assert_eq!(browser_id("--firefox.desktop"), None);
    }
}
