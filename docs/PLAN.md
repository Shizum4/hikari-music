# Hikari Music: Plan

Written 2026-11-29 from Shizu's answers. Every decision below is his.

## What it is

A YouTube Music client that feels like a sibling of Hikari: YouTube Music's layout,
Hikari's skin, and Shiori's virtual-library philosophy (the collection is metadata first,
files are an optional per-device download). Two native apps, no web wrappers:

| Platform | Base | Why |
|---|---|---|
| Android (POCO F6, Meta Quest 3) | Fork of an open-source Kotlin/Compose YouTube Music client (GPL-3), Android module only | Closest to YT Music, best maintained, most wanted features already there |
| Linux PC + laptop | **Sonora** (Rust + GPUI, GPL-3), hard restyle to YT Music web | Native and very light, already has YouTube, lyrics, EQ, downloads |

Plus selected **ArchiveTune** features ported into the Android app.

## Hard rules

- **YouTube account optional (changed 2026-11-30, Shizu).** The app runs signed out by default.
  An account can be connected in one of three uses: import once (then the cookies are
  forgotten), downloads only (signs stream/download requests, never writes), or everything
  (Metrolist-style, likes and playlist edits made on that device go to Google; synced changes
  never do). PC: the account is a pasted Cookie header, no webview login (the no-WebView rule
  below stands). The Library stays the app's own, the account merges into it.
- **Fully separate from Hikari.** Own package id, own data dirs, own hub, own port.
  Hikari Music history never touches Hikari's recommendations and the reverse.
- **Downloads are the library.** Library tab = what is on disk.
- **AMOLED pure black only.** No other themes.
- **Lightweight.** PC targets: idle RAM under ~80 MB, cold start under 1 s, no JVM, no
  WebView. Android: no WebView screens, strip unused upstream modules.
- **Licenses:** both bases are GPL-3, so Hikari Music is GPL-3. Shizu (2026-11-30): no upstream branding, credits or contributor lists anywhere; keep the license files and a GPL-3.0 notice in each app's About.

## Identity

- Name **Hikari Music**, Android id `io.github.shizum4.hikarimusic`
- PC binary `hikari-music`, hub unit `hikari-music-hub.service`, port **8797**
- Repo `Shizum4/hikari-music` (private is fine), updates repo `Shizum4/hikari-music-updates` (public)
- Folder `~/Documents/oCode/HikariMusic`
- Icon: Hikari's icon shape and colors with a music mark (note or play-circle), so they read as siblings.

## Repo layout

```
HikariMusic/
  android/     Android app (git subtree, history kept), desktop/ios KMP targets removed
  desktop/     Sonora (git subtree from Sonora's local-work branch, history kept)
  protocol/    sync JSON schema + fixtures shared by both apps (tests on both sides read them)
  scripts/     publish.sh, install-linux.sh, android.sh
  deploy/      hikari-music-hub.service
  docs/        PLAN.md, HANDOFF.md, UPDATES.md, SYNC.md
```

## UI

### Phone
- YT Music structure, Hikari skin: Hikari's colors, fonts, icon style, profile picker in
  the top bar (tap picture to change name/photo, like Hikari).
- Bottom tabs: **Home / Explore / Library**. Library is the virtual collection (likes and
  added songs, no files needed); a Downloads screen lists the files actually on the device.
- Likes are everywhere: a like control on every song row, album, playlist, player and
  notification. Liked songs and playlists are not a separate "section", they are part of
  Library itself (Library = liked songs, albums, artists, playlists, with filter chips
  like YT Music: Playlists / Songs / Albums / Artists).
- Search in the top bar like YT Music.
- Now playing: YT Music style big cover, Up next / Lyrics / Related tabs, song/video switch.
- Copy Hikari's real tokens from `~/Documents/oCode/Hikari/android/common/src/app/tubehaus/ui/Theme.kt`
  (and the shapes in `Components.kt`), do not eyeball them.

### PC
- YT Music web layout: left sidebar (Home, Explore, Library + playlists), top search bar,
  full-width bottom player bar, full-screen now-playing with Up next / Lyrics / Related.
- Hard restyle of Sonora's `crates/views` and `crates/ui`. Sonora's track tables can stay
  inside Library list views, but the shell and every page are rebuilt to YT Music's look.
- Same Hikari skin and AMOLED black as the phone.

## Playback and downloads (Shiori philosophy)

- Playing something not downloaded **streams** it (temporary cache only).
- **The Library is virtual.** Liking a song, following a playlist or liking an album lists
  it in the profile's Library without downloading anything. Sync only moves metadata.
- **Downloads are optional and per device.** A Download action on a song, album, playlist
  or artist fetches the files for this device; a Remove download action drops them. A song
  can be in the Library with no file, and a download can outlive an unlike.
- The "download when liked" toggles (phone) are opt-in and off by default. No sync path ever
  downloads or deletes a file, so a phone never pulls the PC's library onto its storage.
- **Library is per profile.** Each profile's Library shows what that profile liked, added
  or imported. Files are stored once: if profile B downloads a song profile A already has,
  it silently reuses A's file (reference counted in the index, never shown to the user).
  Imports belong to the profile that ran them.
- Format: best original stream, **no re-encode**. Opus goes into `.opus` (Ogg remux from
  WebM, needs a remux step: research spike in phase 2), AAC stays `.m4a`. Tags + cover
  embedded, `.lrc` lyrics saved next to each file.
- Folders: phone `/sdcard/Music/Hikari`, PC `~/Music/Hikari`, layout
  `Artist/Album/NN - Title.ext` (Sonora's `crates/music/src/downloads.rs` already does this).
  Android needs real shared storage (MediaStore or all-files access), not the base's
  app-private ExoPlayer cache.
- Sync moves only library data (likes, playlists, history, the download record). Each device
  downloads its own files.
- Tools: download whole album / playlist / artist, **keep playlist in sync** (new songs
  in a downloaded playlist are fetched automatically).
- **Import local files** = a real import: files are moved into Hikari's folder structure
  and tags, then the original folder is deleted. Safety, required: show a confirm dialog
  naming the source folder and file count, copy, verify every file (size + hash) at the
  destination, only then delete the source. Any failure leaves the source untouched.
  First real target: `~/Music/Sonora` on the PC.

## Features

From the Android base and ArchiveTune, only these (everything else gets removed or hidden):

- **Audio:** crossfade + gapless, equalizer + tempo/pitch/speed, EBU R128 loudness
  normalization + skip silence.
- **Lyrics:** synced + word-by-word (Apple Music style view), translation + romanization,
  saved with downloads for offline, Shazam-style recognition (then one tap to download).
- **Social:** Listen Together (over the Hikari Music hub, no public server),
  listening stats from local history, Last.fm + ListenBrainz scrobbling, Discord Rich
  Presence (PC native IPC, phone via token).
- **Phone:** Android Auto, imports (Spotify playlists, YT Music Takeout, backups of the
  Android base and ArchiveTune), music videos + canvas.
- **PC video:** in-app, song/video switch inside the Hikari Music window via embedded
  libmpv rendered into GPUI. Canvas in-app too.
- **SoundCloud, no account, both apps:** search, play, download, like, like YouTube results.
  Works through the public `client_id` read from SoundCloud's web JS (how NewPipe and
  yt-dlp do it). Android: NewPipeExtractor's SoundCloud service. PC: small Rust provider in
  `desktop/crates/music/src/soundcloud`. Skip Go+ preview-only tracks (30 s). The client_id
  rotates: re-scrape on 401/403. Results show a small source badge.
- **Home:** signed-out YT Music home/charts/moods, mixed with radios built from local
  likes and history (like Hikari's local recommendations). Per profile.
- **Profiles:** like Hikari, several per device, name + photo, separate likes/history/
  recommendations. Downloaded files on disk are shared between profiles.
- **Open links in Hikari Music (added 2026-11-29), both apps:** YouTube Music and
  SoundCloud links (`music.youtube.com`, `youtube.com/watch` of a song, `youtu.be`,
  `soundcloud.com`, `on.soundcloud.com`) open in Hikari Music instead of the browser.
  Spotify links (`open.spotify.com/track|album|playlist`, `spotify.link`) open Hikari
  Music, which reads the title/artist from Spotify's public page (no account) and
  opens the best YouTube Music match, or SoundCloud when YouTube has none, with
  "no match found" plus a search prefilled when neither exists.
  Android: intent filters (the Android base already has the YouTube ones, keep them from
  phase 0). PC: `hikari-music <url>` + `.desktop` MimeType/x-scheme-handler, single
  instance hands the URL to the running window.
  Browser clicks (Shizu, 2026-11-29): Hikari Music registers as the default https
  handler on the PC. Music links open in it, every other URL is forwarded unchanged to
  the browser that was default before (remembered at install, `xdg-open` fallback).

## Sonora cleanup (PC)

Shizu: YouTube only (plus SoundCloud above). In `desktop/`, delete:
- providers `crates/music/src/{spotify,apple,deezer,subsonic,netease}` (NetEase **lyrics**
  stay if they live under `lyrics/`, check before deleting), `binimum`, `drm.rs`
- crates `webview`, `widevine` (no webwrapper rule), and Sonora's YouTube sign-in paths
- Keep: `youtube`, `local`, `lyrics`, `lrclib`, `kugou`, `musixmatch`, `scrobble`,
  `equalizer`, `downloads`, `potoken`, `artwork`, `spectrum`, `audio`, `sink`, `stream`.

## Sync (copy of Hikari's model)

- The PC desktop binary runs headless as the hub: `hikari-music --hub` in
  `hikari-music-hub.service`. Same code owns the PC library and serves sync.
- Plain HTTP, no accounts, port 8797. Config `~/.config/hikari-music/hub.env` with
  `HIKARI_MUSIC_BIND=100.116.121.87,192.168.100.163` (one listener per address) and
  `HIKARI_MUSIC_PEER=private` (any non-public IP, a single IP means only that device).
  ufw: allow 8797 from 192.168.100.0/24 and on tailscale0.
- Phone: Settings > Your data > Connect to your PC, address `http://100.116.121.87:8797`.
  Merges the current profile's library into the PC's, then polls every ~5 s while open.
- Data: PC `~/.local/state/hikari-music`. Never reads or writes `~/.local/state/hikari`.
- Listen Together runs as a WebSocket room on the same hub.
- Risk to tell Shizu again at setup: no accounts means anyone on home Wi-Fi or the
  tailnet can read and change the library (same as Hikari today).

## Updates (Shiori flow exactly)

Copy `~/Documents/oCode/Shiori/docs/UPDATES.md` and `scripts/publish.sh`:
- `scripts/publish.sh -n "notes"` bumps one version for both platforms, builds the Linux
  tarball first (a broken desktop build stops the release), then the release APK, uploads
  both to a public GitHub release in `Shizum4/hikari-music-updates`, checks sha256 of the
  downloads, writes `latest.json` `{version, versionCode, url, notes, date, linux:{url, sha256}}`
  to a secret gist.
- Give the updates repo a README commit first (GridPacket's publishes failed with 422 on an
  empty repo).
- Android: Settings > Updates + banner on Home. Reuse Hikari's native Kotlin APK installer
  (`~/Documents/oCode/Hikari/android/android/src/main/kotlin/app/tubehaus/android/TubeApp.kt`,
  its FileProvider in that AndroidManifest, update UI in `common/src/app/tubehaus/ui/App.kt`
  and `Platform.kt`), but point it at the GitHub + gist feed, versionCode
  `major*1000000 + minor*1000 + patch`. Release key in `~/.local/share/hikari-music-keys/`
  (outside the repo).
- PC: native code reads the feed itself, checks sha256, swaps `~/.local/bin/hikari-music`
  keeping `.bak`, `systemctl --user try-restart hikari-music-hub`, then "Restart now".
  Builds not running from `~/.local/bin` say "Running from source". Install with
  `install -m755`, not cp.
- Every push gets a publish + "Release x.y.z" commit, like Shiori.

## Phases

Each phase ends with something Shizu can install and try. Slices inside a phase are
independent enough for parallel agents (beads + Agent Mail, see global CLAUDE.md).

0. **Bootstrap.** Create the repo, subtree the Android base into `android/` and Sonora into
   `desktop/`, rename ids/names/icons, both build. Strip sign-in, KMP desktop/iOS targets,
   unused themes, and the Sonora crates listed under Sonora cleanup. Write `docs/HANDOFF.md`.
1. **Skin + shell.** Hikari tokens + AMOLED on Android, Home/Explore/Library tabs, profile
   picker. PC: new YT Music shell (sidebar, search bar, player bar, now-playing).
2. **Virtual library + optional downloads.** Real-folder downloads on both, virtual Library
   (likes and playlists without files), explicit album/playlist/artist download,
   keep-in-sync playlists, Opus remux spike, `.lrc` saving, import with verified move + delete.
   Changed 2026-11-30: likes and sync no longer download; the old "download-first" model
   pulled every synced like onto every device.
3. **Sync + hub.** Protocol in `protocol/`, `--hub` mode + unit + ufw, phone connect
   dialog, profiles synced, Listen Together room.
4. **Updates.** publish.sh, updates repo + gist, Android and PC updaters, first install
   by adb on POCO and Quest, PC install script. After this every version goes through the UI.
5. **Features.** SoundCloud on both, audio set, lyrics set + recognition, scrobbling, Discord RPC, stats,
   Android Auto, imports, videos + canvas, local-taste Home, open links (YT Music,
   SoundCloud, Spotify match).
6. **Replace Sonora.** Import `~/Music/Sonora` through the importer, confirm the PC app
   covers what Sonora did, then ask Shizu **Y/N** before deleting
   `~/Documents/oCode/Sonora`, its build cache and any Sonora install. Nothing is deleted
   without that answer.

## Facts from other projects that will bite

- POCO HyperOS may refuse `adb install` (INSTALL_FAILED_USER_RESTRICTED) until Shizu taps
  "Install via USB" on the phone.
- Emulator: run with `-gpu swangle_indirect`.
- Hikari: build Android with `JAVA_HOME=/usr/lib/jvm/java-21-openjdk`.
- Sonora: clear `target/debug/incremental` when it passes 10 GiB (see its HANDSOFF.md).
- Ports in use: 7717/7718 Kaira, 7719 Shiori, 7720 app-updates feed, 8796 Hikari.
- Tailscale IPs: PC 100.116.121.87, POCO 100.102.217.125, Quest 100.77.120.113,
  laptop 100.90.198.100.
