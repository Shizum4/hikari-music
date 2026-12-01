# Hikari Music 0.2.2 live TODO

## Current state

2026-12-02. 0.2.2 fixes PC gradient in normal player, preserves liked timestamps on re-like/import, and hardens Android YouTube account sync (no vote sync in non-FULL modes, 403 account-menu not treated as hard session expiry).

## Checklist

- [x] PC: show ambient gradient in normal Now Playing when global gradient setting is on.
- [x] PC: preserve existing like timestamp on re-like/re-import so imported songs keep their position.
- [x] Android: skip pending vote sync when YouTube writes are not allowed (prevents sync-failed warning in importer/downloader modes).
- [x] Android: do not treat account-menu 403 as hard session expiry (reduces false relogin).
- [x] Bump to 0.2.2, build, publish, push.

## Checklist

- [x] Create release plan, TODO and handoff rule.
- [x] SoundCloud artist sets and individual album tracks for El antisocial.
- [x] SoundCloud canonical share URLs for albums and tracks on both clients.
- [x] Incoming SoundCloud links on both clients.
- [x] Combined artist profile (single profile, merges all matching SoundCloud artists).
- [x] Independent Android download notification preference.
- [x] Visible download queue and progress on both clients.
- [x] Direct download priority and feedback on both clients.
- [x] Downloads work on VPN-blocked networks (selective proxy via novpn.slice).
- [x] Linux gradient default and setting.
- [x] Linux sequential playlist Play and separate Shuffle.
- [x] Playlist and Likes search on both clients.
- [x] Android keep-awake player preference, default off.
- [x] Linux player controls, track menu, sizing, and persistent volume slider.
- [x] PC player layout (track info centered, redundant buttons removed, buttons enlarged).
- [x] Connect song and queue routing from the phone to the PC.
- [x] Connect bilateral Listen separately, Reconnect, and Move with the specified queue ownership.
- [x] Connect Android volume slider reflects receiver state.
- [x] Optional Hikari YouTube account and library integration, default off (deferred: endpoints mapped, no bridge code).

- [x] Physical ADB and Linux verification, version bump, signed artifacts, PC install, push, publish and validate feeds (0.2.1 published; PC binary installed; gist/latest.json points at 0.2.1).

## Work log

- 2026-12-01. Located the repo and checked build and prior-release notes. Created the plan and this tracker. Starting SoundCloud investigation with the provided artist and album.

- 2026-12-01. SoundCloud set links: api-v2 permalink_url for sets carries title words the stored slug lacks, so resolve 404s and shares are corrupt. Fixed both clients: canonical share URLs rebuilt from permalink + user permalink; resolve retries progressively shorter slugs. Verified EP opens as 6 tracks.
- 2026-12-01. Combined artist: search now folds all matching SoundCloud artists into the single YouTube Music profile (no duplicate profiles). Verified on device.
- 2026-12-01. Connect: tap-to-play while PC is active routes through playOnRemote (replace-and-play). Hub restarted with 0.2.0 binary (fixes "Invalid connect message").
- 2026-12-01. Mobile download feedback: playlist/album download button shows DOWNLOADING state immediately.
- 2026-12-01. Downloads on VPN-blocked networks: fixed via selective proxy (tinyproxy on PC in novpn.slice, listening on Tailscale IP 100.116.121.87:8888). Android app's shared OkHttp client uses custom ProxySelector routing only YouTube/Googlevideo domains through the proxy. Verified: PO token minting and stream resolution succeed through proxy.
- 2026-12-01. PC layout: track info centered, redundant queue/lyrics buttons removed, volume slider always visible, bar buttons enlarged (40->48px).
- 2026-12-01. 0.2.1 released: signed APK + Linux binary uploaded to Shizum4/hikari-music-updates (v0.2.1), gist/latest.json updated to 0.2.1. PC binary and phone release installed. Debug app uninstalled.

## Resume here

All 0.2.0/0.2.1 items complete. Hikari YouTube fork integration deferred (endpoints mapped, no bridge code). Optional follow-ups: Hikari YouTube account sync.