# Hikari Music: Handoff

Updated 2026-12-02. PLAN.md is the source of truth. Everything lives in
`~/Documents/oCode/HikariMusic`. Worktrees are in `.worktrees/` and screenshots are in `docs/screens/`.

## 0.2.3 (2026-12-02)

- PC: cover tint is applied when ambient is enabled (not only fullscreen), so the normal Now Playing gradient reacts to cover colors.
- Android: passive YouTube session checks no longer wipe the stored session on 401/403/logged-out responses; explicit checks still invalidate and prompt re-login. This targets random relogins and account-load instability.

## 0.2.2 (2026-12-02)

- PC: ambient gradient now shows in normal Now Playing when the global gradient setting is on (not only fullscreen/per-song ambience). Background is not painted solid over the ambient.
- PC: `like_track`/`like_collection` preserve the existing liked timestamp when an item is already liked, preventing imported/synced songs from jumping to "recently liked".
- Android: pending vote sync is skipped when YouTube writes are not allowed, avoiding "Could not sync with YouTube Music..." in importer/downloader modes.
- Android: account-menu 403 is no longer treated as a hard session expiry (401/logged-out JSON still invalidates). This reduces false relogins; device needs real-login verification.

## 0.2.1 (2026-12-01, published)

Published (versionCode 2001) and installed on the PC (binary answers 0.2.1) and the POCO (adb,
signed release APK). The code is on branch `release/0.2.0`. gist `latest.json` points at 0.2.1.
Debug package uninstalled.

- SoundCloud: single combined artist profile (merges all matching SoundCloud artists), canonical
  share URLs, incoming links resolve, albums addable to library.
- Downloads: work on VPN-blocked networks via selective proxy (tinyproxy in novpn.slice on PC,
  only YouTube/Googlevideo traffic proxied; other traffic keeps ProtonVPN). Instant DOWNLOADING
  feedback on button. Independent notification channels. Direct-download priority.
- Connect: tap-to-play routes to active device, Listen separately/Reconnect/Move work, volume
  slider reflects receiver state. Hub on 0.2.0.
- PC: gradient background option (default on, Appearance), sequential Play vs separate Shuffle,
  playlist/Likes search, player controls/track menu/persistent volume slider, enlarged bar
  buttons (48px), track info centered, redundant queue/lyrics buttons removed.
- Android: keep-awake option (default off), playlist/Likes search.
- Network: tinyproxy running on PC (100.116.121.87:8888) in novpn.slice, enabled for boot.

## 0.2.0 (2026-12-01)

Published (versionCode 1010) and installed on the PC and POCO. Superseded by 0.2.1.

Verification rule for future work. Start with Android on the physical phone via ADB. Use the PC
first when the request explicitly identifies a PC issue, then check the phone where applicable.
Use a physical device for Android checks.

## 0.1.10 (2026-12-01, Shizu's fix list)

Published (release commit `6d3be4a6`, versionCode 1010) and installed on the PC (binary, hub and app
answer 0.1.10, app runs in `novpn.slice`) and the POCO (adb, signed release APK). The code is
`2762526c`, tests 64 Android + 136 Rust + 67 protocol fixtures green.

- Android no longer shows "Could not sync with YouTube Music" for passive refreshes (`account`,
  `library`, `history`, `playlist-membership` are filtered out of the global snackbar).
- SoundCloud: the client ID is scraped from the current public scripts and seeded into NewPipe, and
  an auth failure retries with a fresh one, so SoundCloud artists and albums are in search again.
- Download All follows the presentation sort (date added, A-Z, whatever the screen shows), skips
  files already saved, and shows progress in the collection header and on every song row (circle,
  then checkmark). Song menus no longer toast "queued". A second Explore tap opens Search focused.
- Crash: `HikariDownloadSettings.moveDownloads` toasted from a worker thread; UI and toast now run
  on the main dispatcher.
- Hikari Connect: song picks and Play next go to the active device, the picker is only
  "Move playback to" plus "Listen separately"/"Reconnect", reconnect drops the separate device's
  local queue, and moving playback to a device replaces that device's queue with the source's.
  Works both ways and with every connected device.
- Not re-verified on the POCO after the release build: full playlist progress and cross-device
  playback (the 0.1.10 commit was verified on an Android 15 emulator before publishing).

## 0.1.7 (2026-11-30 evening, bead HikariMusic-745)

Published (release `d7d01057`), installed on the PC (binary + hub, hub answers 0.1.7). POCO/Quest
update from the in-app prompt. Branches `desk-017` and `android-017` merged.

- Both: YouTube Music account in Settings with off / import once / downloads only / full. PC signs in
  by pasting the Cookie header (no webview, PLAN.md notes it), Android through Google's page. Import
  and downloads modes refuse every write to Google (likes, playlists, subscriptions, feedback, play
  stats). Import merges likes, playlists, saved albums, subscriptions without duplicates and without
  resurrecting tombstoned likes. Full on Android uses Metrolist's merge: every local like (synced ones
  too) becomes a YouTube like, so a confirm dialog with the count shows first. Full on PC pushes only
  likes/edits made on the PC. Real Google sign-in is untested on both.
- Both: unified YouTube + SoundCloud search with dedupe, SoundCloud tracks show real artist/album
  (separate SoundCloud artist/album pages not built), Home puts own shelves first, auto-download on
  like (default on, UI likes on that device only, never synced/imported likes, no back-fill),
  languages trimmed to en es ja pl de ru zh (+ko on Android, PC has no Korean).
- Android: ArchiveTune-style player (screens `docs/screens/017-*`), Connect button in the player
  (orange while another device plays, idle phone mirrors the remote song and controls it), top-bar
  Connect removed, Download all in playlist/album/Liked headers, artist pages capped at 8 shelves.
  Not done: tapping queue rows while mirroring a remote device.
- PC: updater checks at start + every 15 min with an Update/Later prompt and a What's new card,
  likes sorted newest first, sidebar play buttons, Connect button orange + remote song in the bar.

## Desktop and Android follow-up to 0.1.5

Hikari Music 0.1.6 is published on GitHub for Linux and Android, with the source archive. The
release commit is `6fb8f26f`. All three uploaded assets matched the local checksums and the
public update feed reports 0.1.6 (Android version code 1006).

The PC window and sync hub were restarted and verified on 0.1.6. The previous PC build is
available through the updater's rollback backup. The Android package was published for in-app
updating. This release session installed the PC build.

- Hikari Connect now has a picker and remote controls in the PC player bar and the Android
  Home, Explore, and Library top bars. The Android playback service owns the socket and starts
  for a linked foreground profile even if the phone is idle. Move playback continues at the
  current track and position with the shared queue in its existing order. The protocol carries
  up to 500 shareable tracks around the current song.
- The PC registers a batch of download requests with one vault flush before the worker begins.
  Home keeps Quick picks, shows a From your library shelf and smaller artwork and headings, and
  updates the content layout when the sidebar divider moves.
- Android shows a modal as soon as it detects an available version. Update and Later acknowledge
  the prompt, and Home and Settings show the available update. A failed recheck keeps a previously
  detected update visible.
- Android Library uses playlist membership for local counts and falls back to member artwork for
  the cover. The Liked tile is available again. Local edits trigger a debounced sync and the
  foreground poll picks up remote edits. Synced metadata stays separate from downloads.

The desktop test app and Android emulator transferred real playback in both directions on an
isolated 0.1.5 hub. The emulator connected while idle, separate remote pause and resume commands
reached the active device, and the synced playlist appeared with artwork and two songs. A new
Android playlist reached the hub automatically in about one second. Desktop resizing was checked
in a test window. The desktop vault persisted and reloaded 2,004 synthetic download requests in
one batch. A complete download of the user's Favorites and a live update prompt from a future
release still need device verification.

## Where things are right now

- **2026-11-30: 0.1.5 is published** (release commit `2b30048f` on `origin/main`, assets
  checked by sha256, `latest.json` points at it with four highlights). It contains everything
  below that was merged by then: debrand, Connect hub and PC state layer, the YouTube Music PC
  UI, the Android Library fix, the Android Sync page and the Android update splash and What's new
  card. Installed on the PC (binary and hub, the hub answers 0.1.5; the open window runs 0.1.4
  until relaunched). POCO and Quest are still on 0.1.2: update them from the banner, then re-pin
  the home-screen icon and widgets (the debrand changed the component names), and look at the
  What's new card on Home once (first time it renders on a device).
- **2026-11-30: debrand (merged into main, not published).** Kotlin packages are
  `io.github.shizum4.hikarimusic.{android,shared,listentogether,opus}`, the custom link scheme is
  `hikarimusic://`, About shows only name, version and "Licensed under GPL-3.0". Listen Together has no
  public default server (hub or a custom server only). Kept on purpose: the `com.metrolist.innertubex`
  dependency (YouTube extraction), the faraday player-config registry, the Discord app id and its
  `metrolist-auth://` redirect, and on-disk names (prefs files, Keystore aliases, `Metrolist/Cache`,
  `METROLIST_LOCAL` lyrics rows, queue-source tags, `#metrolist-refresh` artwork fragment, Device Connect
  crypto labels, which feed pairing fingerprints). App start
  re-enqueues WorkManager jobs once (`hikari_migrations` prefs) because 0.1.4 stored the old class
  names. Upgrading from 0.1.4 drops placed widgets and the home-screen icon (new component names).
- **2026-11-30: the Library is virtual on both platforms.** Liking a song, following a playlist
  or liking an album lists it without downloading. Sync only moves metadata and never starts or
  deletes a download. Files arrive only from an explicit Download action or an import. See
  "Virtual library change" below for the exact diff and the one-time cleanup.
- 0.1.4 (virtual Library + PC Favorites tile) was published: release `d6556bda` on `origin/main`, assets checked by
  sha256, update feed points at it. Installed on the PC (window + hub), not on the POCO yet.
- PC Library > Playlists starts with a "Favorites" tile (`hm-liked`, `store::LIKED_PLAYLIST`)
  listing the likes, like YouTube Music's Liked Music. It exists only in the window's Library
  state (`Library::refill`), never in the store or sync. It has no rename/delete/reorder, is not
  an "add to" target, and its songs get the normal track menu. Own playlists (this tile too) now
  show a Download button, since a virtual playlist may have no files.
- Both Phase 5 branches are merged into `main`. Desktop has crossfade, skip silence, profile-based
  Home shelves and Listen Together. Android has SoundCloud, Home shelves and Listen Together through the hub.
- Android Home now reads profile likes. SoundCloud playback resolves the public track URL before
  handing it to NewPipe. The Android room form accepts six-character Hikari hub codes.
- Verified 272 desktop tests, an optimized Linux build, 55 Android unit tests and 36 protocol
  fixtures. The desktop test window rendered the new icon and scaled with Ctrl+plus. The emulator
  imported a Takeout ZIP, synced its playlist and like to an isolated PC hub, and played a SoundCloud
  search result. The emulator joined a desktop room and both clients displayed the two participants.
  Playback alignment across both clients and Android HLS downloads still need a final retest.
- Workspace formatting checks reported existing Rust and Kotlin violations.
- 0.1.2 is published and the release commit `efc36f2f` is on `origin/main`. The Linux binary and the
  signed APK are installed on the PC and POCO. The hub reports 0.1.2 on loopback, LAN and Tailscale.
  The PC launcher still uses `novpn.slice`. The player was active during installation and loads the
  new binary on the next launch. Quest installation is handled by Shizu from the phone.
- The first packaging attempt hit system memory pressure. The successful retry ran with the emulator
  closed, one Cargo job and a 7 GiB memory cap, then verified all three published archive hashes.

## 2026-11-30 afternoon session (published in 0.1.5)

- **kpk.2 PC UI (merged, branch `ytm-ui`).** Added: artist page immersive header, search as YouTube
  Music's single ranked list with Songs/Artists/Albums/Playlists chips (pressing the chosen chip
  again shows everything) and a top-result card with three songs beside it, now playing tabs as
  the underlined uppercase row. State change: a query that equals an artist's name puts that artist
  first (`state/src/search.rs::rank`), since library songs get +60 and used to outrank it. Fixed
  the `album_grid` capped-card test for the new grid constants. Desktop tests: about 390 green.
  Still open: context menus restyle, Library tile subtitles, queue rows with durations and a
  highlighted current row, the Connect device button next to the volume.
- **kpk.4 Android (merged, branch `android-sync`).**
  - Library "empty" bug: `hikariLibrarySongs` only listed songs with a finished download, and
    likes do not live in `song.liked` at all but in `SongLikeState.likedSongsFlow`. The Library
    now lists the likes list, songs with `inLibrary`, held downloads, saved albums
    (`hikariSavedAlbums`, bookmarks) and every owned playlist, files or not.
  - Settings > "Sync with your PC" is its own page (`SettingsPageId.SYNC`, first in Storage &
    data), found by settings search ("sync"), showing the PC address, last sync or the failure,
    "Sync now" (shows Syncing…) and Disconnect. The old group under Storage is gone.
  - Proven on the emulator against an isolated hub (127.0.0.2:8797 via socat on
    127.0.0.1:18797, isolated XDG dirs in `/tmp/hmhub`): phone likes reached the hub, a like merged
    into the hub doc showed first in Library > Songs, and `cached_audio` DOWNLOAD rows (1) and
    live holds (3) did not change.
  - Watch out: the emulator's debug app was still linked to `10.0.2.2:8797`, which is Shizu's
    real hub. It is linked to the test hub now. Unlink before the next emulator session.
- **kpk.5 Android (merged).** Update checks on start, on every resume and every 15 min (the gate
  is 5 min, the gist CDN cache). The first launch of a new version always fetches, so Home gets
  that release's What's new. A splash dialog once per new version (`updatePromptVersion`), with
  Update and Later. Home shows a What's new card (version badge, highlights, close) until closed,
  replacing the release-notes sheet. `latest.json` has an optional `highlights` list:
  `scripts/publish.sh -H "icon|title|text"` (repeatable). Icon names: sync devices download
  library search design update music together. Splash and card are untested on a device (no feed
  to point at): check them on the POCO when 0.1.5 goes out.
- `highlights` is safe for installed clients: 0.1.2 Android decodes with `ignoreUnknownKeys` and
  the 0.1.4 PC `Feed` struct has no `deny_unknown_fields`. Give the PC struct `#[serde(default)]`
  for `highlights` when the PC half lands. Before publishing, render the What's new card once on
  the emulator (seed `pendingUpdateReleaseJson` with the debug build's versionCode) and scroll
  Home: it sits in the top-bar column that collapses on scroll.
- Shizu's real hub only has the Shizunagi profile: the old emulator link left no test profile.
- Choice for Shizu: Library > Albums on the phone now derives albums from every like (2358 likes
  means hundreds of albums nobody saved), plus saved albums. Keep, or show saved albums only like
  YouTube Music?

Next (0.1.6): PC halves of kpk.4 (Sync in Settings, same state and Sync now) and kpk.5 (checks,
splash, card in GPUI, `#[serde(default)]` on `highlights`), the kpk.2 leftovers, then kpk.6
Connect clients.

## 0.1.5 batch (Shizu's asks 2026-11-30; 0.1.5 shipped part of it, the rest goes in 0.1.6)

Epic bead `HikariMusic-kpk`. Shipped in 0.1.5: debrand (kpk.1), the Connect protocol, hub and PC
state layer (kpk.3), and the items marked done below. Builds and emulator sessions share
`flock /tmp/hm-build.lock` with `systemd-run --user --scope -p MemoryMax=7G` (swap is full on this
PC, earlier parallel agents died). Agent worktrees live in `.worktrees/`.

To do, in order:

1. **PC UI like YouTube Music** (kpk.2, shipped in 0.1.5). Done: top bar, sidebar, Home shelves,
   player bar, album/playlist and artist pages, search, now playing tabs. Left: context menus,
   Library tile subtitles, queue rows with durations, the Connect device button next to the volume.
2. **Sync clear and searchable** (kpk.4). Android parts shipped in 0.1.5, PC part open.
   - Android: a top-level Sync entry found by settings search, clear state, and "Sync now".
   - Fix the Library tab showing "empty" with likes present (already broken in 0.1.4).
   - Prove against an isolated hub that a sync merges both libraries and starts no download.
   - PC: the same for its settings (after kpk.2 lands, the views belong to that branch until then).
3. **Updates** (kpk.5). Android half shipped in 0.1.5: check on start, on resume and every 15 min
   (the gist CDN caches about 5 min), a splash when an update drops, and a one-time "What's new" card
   on Home copied from regular Hikari's old 1.5 card (`git show 948d44f^:web/y/pages.js`, `hello10`).
   latest.json gets an optional `highlights: [{icon, title, text}]` filled by publish.sh.
   PC half after kpk.2: the same checks, splash and card in the GPUI app.
4. **Connect clients** (kpk.6).
   - Android/Quest in branch `android-connect` (in progress): socket held by the media service, a
     device sheet in the mini and full player, transfer, and remote controls.
   - PC after kpk.2: a device button next to the volume, using `Sonora::global(cx).connect`.
   - Fixes from the hub slice: a transfer to the device that is already active does nothing, an
     editable device name (the PC uses /etc/hostname now), and no stale queue from a new active device.
   - End-to-end test on the POCO, Quest and PC.
5. **Publish** (kpk.7). 0.1.5 done 2026-11-30 with
   `publish.sh -n ... -H "icon|title|text"` (run under the build lock with `MemoryMax=8G`). The
   next batch is 0.1.6.

Open choices for Shizu: own Discord app id (Discord presence still uses Metrolist's), and whether the
removed upstream copyright headers stay removed (GPL gray area, the APK and source ship publicly).

## Later (after 0.1.5)

1. **PC song recognition** (bead oyc). Port Android's recognition flow to Rust with one-tap likes and downloads.
2. **PC in-app video and canvas** (bead 3p0). Render libmpv into GPUI and add the song/video switch.
3. Optional. Add a SoundCloud fallback for tracks YouTube refuses, install WARP, and show hub-only
   profiles in the PC profile picker.

## Hikari Connect (in progress)

Merged from branch `connect` (bead HikariMusic-kpk.3): device presence, remote control and
transfer per hub profile. Spec: SYNC.md "Hikari Connect", frames `protocol/schema/connect.json`.

What exists:

- Hub: `desktop/crates/sonora/src/hub/connect.rs`, route `GET /api/connect`. Presence, active
  device, fan-out of the active device's state and queue, commands to one target, transfer,
  reconnect-replaces, 90 s expiry, profile isolation. Tests in that file and
  `hub/mod.rs::connect_transfers_playback_over_the_router`.
- PC client: `desktop/crates/state/src/connect.rs`, entity `Sonora::global(cx).connect`. It
  connects to `HIKARI_MUSIC_HUB` (default `http://127.0.0.1:8797`, as Listen Together), says hello
  with the vault's sync id, re-says it on a profile switch, retries forever (2/5/10/30 s), publishes
  while it plays or is active, applies commands to `Playback`, and plays a transfer.
  View API: `devices()`, `this_device()`, `active()`, `active_here()`, `state()`, `position()`,
  `remote_queue()`, `link()`, `error()`, `command(to, ConnectCommand::..., cx)`,
  `transfer(to, cx)`. It calls `cx.notify()` on every change, so a view `cx.observe`s it.
- Not tried live: the hub port is fixed at 8797, which is Shizu's running hub, so only the
  in-process and port-0 router tests ran.

What the client slice must do:

1. PC view (views/ is being redesigned, so none was added): a device picker in the player bar
   (devices with kind icons, the active one marked), remote controls that send `command` to
   `active()` when `!active_here()`, and "Play here" / "Play on X" calling `transfer`.
2. Android: mirror `state/src/connect.rs` with the same frames. Stable device id in prefs, kind
   `phone` or `quest` (Quest: check `Build.MANUFACTURER == "Oculus"`), hello with the linked
   profile's sync id to the hub address HubSync uses. Hold the socket in the media service while it
   plays, so the phone stays listed and controllable. Apply `command` and `play` to the player,
   publish `state` and `queue` by the "Active device" rules, and add the picker UI.
3. Then retest on the POCO + PC: phone plays, PC sees it, PC pauses it, PC pulls the song, phone
   becomes the controller.

## Where each phase stands

| Phase | State |
|---|---|
| 0 Bootstrap | Done |
| 1 Skin + shell | Done on both (screens in `docs/screens/p1-*`) |
| 2 Virtual library + optional downloads | Done on both. Changed 2026-11-30 from download-first: likes/playlists are virtual, sync never downloads, explicit Download actions and imports are the only file sources |
| 3 Sync + hub | Done on main: PC hub (`hikari-music --hub`, unit enabled, ufw 8797 LAN + tailscale0, `~/.config/hikari-music/hub.env`), phone client `sync/HubSync.kt` (likes, downloads, history, own playlists, unlike setting, profile name). Listen Together UI on both platforms |
| 4 Updates | 0.1.5 published 2026-11-30, installed on the PC. POCO and Quest on 0.1.2 until updated from the banner |
| 5 Features | On main: PC SoundCloud links, Takeout import on both apps (PC Settings > Downloads and `hikari-music --import-takeout <dir>`; Android Settings > Backup & import, zip), `hikari-music --like-playlist <link>`, new icon (Android sparkle + note) on PC, zoom (Ctrl +/-/0, Ctrl scroll, all metrics follow the font size). Desktop crossfade and skip silence, profile-based Home and Listen Together are merged. Pending PC song recognition and in-app video plus canvas. |
| 6 Replace Sonora | Done 2026-11-29: 6683 files imported, Sonora deleted |

## Virtual library change (2026-11-30)

Problem: a like on either device downloaded a file, and every sync pulled the other device's
download list onto the device. Shizu's 9097-song library became a download queue, and the 780
songs YouTube refuses kept retrying on every start.

Model now, copied from Shiori: library membership and files are separate. A like, playlist add or
album like creates a virtual entry in the profile document and the device file table, with no
path. Playing a virtual entry streams it. `doc.downloads` is a record of explicit downloads, never
a trigger.

PC (`desktop/crates/state/src/vault`):

- `store.rs::hold` writes `doc.downloads` only for the `dl` reason; `release` tombstones it only
  for `dl`. Likes, playlist and album holds stay out of the download record.
- `reconcile` holds synced likes/playlist items virtually and fetches nothing. It no longer
  applies `doc.downloads` and no longer releases a download because another device removed it.
- `unfinished` (restart resume) only returns entries held for `dl` or `import`.
- `Vault::tracks` lists the whole Library (virtual included), not only files on disk.
- `like_track`, `like_album`, `like_playlist`, `add_to_playlist`, `add_album_to_playlist` and
  Takeout imports never fetch. `download`, `download_album`, `download_artist`,
  `download_playlist` and keep-in-sync playlists still do.
- `--like-playlist` and `--import-takeout` now print that nothing downloaded.

The old `doc.downloads` entries left by likes are harmless: nothing reads them as a request any
more. The file table keeps its LIKE holders, so old likes still show in the Library, and files
that were already on disk stay.

Android: the same split. `SongLikeState.addLikes(..., download = false)` from the hub applies a
like without fetching; `toggleLike`/`addLikes` download only when `autoDownloadOnLike` is on.
Album likes and saved playlists honor `autoDownloadSavedCollections`; adding a song to a playlist
never downloads. `HubSync.apply` no longer calls `LibraryHolds.want`/`release` for likes,
downloads or playlists, so a synced download record touches no files. Explicit downloads
(`MediaDownloadAction`, `SongDownloadManager`) are unchanged. Takeout import adds likes and
playlists without downloading. Both auto-download settings default to off. Unliking still follows
the existing "unlike action" setting (keep or delete the file).

Tests: desktop `cargo test -p state` 98 green. Android `:shared:compileAndroidMain`,
`:androidApp:compileDebugKotlin` and `SyncMergeTest` green. Not yet tried on the POCO or the
emulator: check that a like from the PC shows on the phone with no download starting.

## Shizu's library on the PC (2026-11-30)

- Takeout `~/Downloads/Programs/Takeout` imported: 1244 library songs as likes, 5 playlists
  (Watch later skipped), newest 5000 of 6636 YouTube Music plays. Google's Takeout has no "Liked
  music" list, so Shizu shared it as playlist PLWiGFP9RhG2c, imported with `--like-playlist`:
  2004 songs, 2358 likes in total. State backups from before: `/tmp/hm/state-backup-before-takeout`,
  `/tmp/hm/state-before-likes` (tmp, may vanish).
- Downloads: 780 of 9097 file entries still without a file. The retries fail with YouTube
  "UNPLAYABLE / This video is not available", and yt-dlp on the same line agrees: most are blocked
  in Shizu's region (home line is Total Play, Mexico) or deleted. Since the 2026-11-30 virtual
  library change these are plain virtual entries: nothing retries them. A Download action (or a
  SoundCloud fallback, not built) is the only way to fetch one.

## Network: VPN split tunnel (machine setup, outside the repo)

The PC's traffic exits through ProtonVPN (M247 datacenter IPs), which YouTube bot-checks (403 PO
token, "Sign in to confirm you're not a bot"). Shizu chose a custom split tunnel that keeps
Proton's kill switch:

- `~/.config/systemd/user/novpn.slice` and `novpn-anchor.service` (sleep, keeps the slice's cgroup
  alive).
- Root `/etc/systemd/system/hikari-novpn.service` runs `/usr/local/sbin/hikari-novpn`: fwmark
  0x1717 -> table 1717 (default via the LAN gateway on enp6s0), nft `inet hikari_novpn` marks
  sockets of `novpn.slice` and masquerades them on enp6s0.
- `~/.config/hikari-music/novpn-slice` = `novpn.slice`; `scripts/install-linux.sh` then writes
  `Exec=systemd-run --user --scope --quiet --slice=novpn.slice hikari-music %U` into the launcher.
- Start the app by hand with `setsid -f systemd-run --user --scope --quiet --slice=novpn.slice
  ~/.local/bin/hikari-music </dev/null` (without `</dev/null` it got stopped by the terminal after
  a few hours, downloads froze). Plain `hikari-music` from a terminal goes through Proton.
- Shizu: next time switch the VPN with WARP, not Proton profiles (WARP is not installed yet).

## Integration notes (2026-11-29)

All eight agent branches (p2-*, p3-hub-room, p4-*-updater, p5-*) died mid-session at 13:57 with
uncommitted work. Each was salvaged as a `wip(...)` commit, finished, and merged into main.
Fixes made while merging: the in-flight download test, the SoundCloud audio error type and
client_id test data, the Android updater screen (missing brace and import), the v69 Room identity
hash (without it upgrades were offered the legacy-install migration), SoundCloud likes sync as `sc:<id>`.

Verified: desktop `cargo test -p music -p state -p sonora -p profile-vault` green, release build,
`--hub` answered health/merge/profiles on 127.0.0.1. Android 365 unit tests green, debug APK
installed over the P2 build on the emulator (68 -> 69 migration), launches without FATAL.

Known gaps worth a look:
- A profile the phone "adds as new" on the hub has a library document but no entry in the PC
  window's `profiles.json`, so the window does not list it yet.
- Downloads are per device now, so the hub and the window never fetch a phone's likes. The PC
  fetches only what the user downloads on the PC.
- Phone cleartext is allowed only for 100.116.121.87, 192.168.100.163, 127.0.0.1 and 10.0.2.2
  (`network_security_config.xml`). A new PC address needs a line there.
- Version is still Sonora's 0.42.2 in `desktop/Cargo.toml` until the first `publish.sh`.

## Build and run: Android

Needs `android/local.properties` with `sdk.dir=/home/takefumi/Android/Sdk` (gitignored), and JDK 25 (root build.gradle.kts requires >= 25.0.5.1, so the plan's Java 21 line
is wrong for the Android app). Temurin 25.0.5.1 is in `~/.gradle/jdks`. `~/.jdks/loom-ea-25` gets
auto-detected and fails, so turn auto-detect off:

```
cd android
J=$HOME/.gradle/jdks/jdk-25.0.5.1+2
JAVA_HOME=$J ./gradlew -Dorg.gradle.java.installations.auto-detect=false \
  -Dorg.gradle.java.installations.paths=$J :androidApp:assembleDebug
# APK: androidApp/build/outputs/apk/debug/androidApp-debug.apk (all 4 ABIs)
# id:  io.github.shizum4.hikarimusic.debug
```

Emulator: `ANDROID_AVD_HOME=~/.config/.android/avd ~/Android/Sdk/emulator/emulator -avd shiori35 -gpu swangle_indirect`
then `adb install -r <apk>`. Verified: launches, no FATAL, signed-out Home, Settings has no
account rows, `am start -a android.intent.action.VIEW -d 'https://music.youtube.com/watch?v=dQw4w9WgXcQ'`
opens and plays. libopusV2JNI is ARM only, x86_64 falls back to the platform decoder.

## Build and run: PC

```
cd desktop
RUSTFLAGS="" cargo build --release -p sonora   # .cargo/config.toml wants mold, not installed
target/release/hikari-music
# hub: HIKARI_MUSIC_BIND=127.0.0.1 HIKARI_MUSIC_PEER=private target/release/hikari-music --hub
```

- Bin `hikari-music` (crate dir still `crates/sonora`). Dirs `~/.config|.local/share|.cache|.local/state/hikari-music`,
  downloads `~/Music/Hikari`, MPRIS `org.mpris.MediaPlayer2.hikari-music`, socket `@hikari-music.sock`.
  strace showed zero access to Sonora paths and to `~/.local/state/hikari`.
- Cold start ~0.73 s to window mapped.
- **Idle RAM (72 s, nothing playing): RSS 264 MiB, PSS 254 MiB, anon 66 MiB. Target ~80 MB: missed.** P1 forced the NVIDIA-only ICD (drops libLLVM): ~193 MiB.
  File-backed driver/code pages dominate: libnvidia-gpucomp 49, own code 41, libLLVM 25,
  nvidiactl 16, eglcore 13. libLLVM/libgallium loaded suggests Mesa Vulkan beside NVIDIA
  (lead, untested). Long-running Sonora sits at 62 MiB after page-out, so compare like for like next time.

## Decisions taken in Phase 0

- `desktop/crates/music/src/netease` kept: it lives outside `lyrics/` but is only a NetEase lyrics provider.
- PO token: Sonora minted it in the hidden webview. Webview is gone (plan rule), so streams use
  the cold-start token only (`potoken.rs` kept). Tracks may stall on a flagged IP. Needs a non-webview
  minter (Phase 2 or 5).
- Android sign-in: UI and routes removed, `innerTubeCookie` always reads empty (auth layer left inert).
- Android themes: theme prefs are constants (pure black), pickers removed, prefs kept so backups validate.

## Known leftovers

- Android: onboarding "bring your account", tv_banner, widgets follow system colours, import flows
  (Spotify etc.) are WebView screens.
- PC: packaging/CI (flatpak, nix, .github, Windows/macOS) still Sonora and broken by the bin rename,
  Discord app id is Sonora's (off by default), pl/cs translations, no .desktop/icon installed yet,
  no playback test done, `login-*` strings unused.
- Link handling (added to PLAN.md, Phase 5): upstream Sonora branch `upstream/feat/open-links`
  is worth reading first.
