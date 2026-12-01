# Hikari Music 0.2.0 live TODO

## Current state

2026-12-01. Baseline main and origin/main agree at `45351e35` locally. The tree was clean. 0.1.10 is the previous documented release. The physical POCO appears via LAN and Tailscale ADB. Both Hikari Music and the Hikari YouTube fork are installed on it.

## Checklist

- [x] Create release plan, TODO and handoff rule.
- [ ] SoundCloud artist sets and individual album tracks for El antisocial.
- [ ] SoundCloud canonical share URLs for albums and tracks on both clients.
- [ ] Incoming SoundCloud links on both clients.
- [ ] Independent Android download notification preference.
- [ ] Visible download queue and progress on both clients.
- [ ] Direct download priority and feedback on both clients.
- [ ] Linux gradient default and setting.
- [ ] Linux sequential playlist Play and separate Shuffle.
- [ ] Playlist and Likes search on both clients.
- [ ] Android keep-awake player preference, default off.
- [ ] Linux player controls, track menu, sizing, and persistent volume slider.
- [ ] Connect song and queue routing from the phone to the PC.
- [ ] Connect bilateral Listen separately, Reconnect, and Move with the specified queue ownership.
- [ ] Connect Android volume slider reflects receiver state.
- [ ] Optional Hikari YouTube account and library integration, default off.
- [ ] Optional Spotify playback and library integration feasibility and implementation.
- [ ] Physical ADB and Linux verification, version bump, signed artifacts, PC install, push, publish and validate feeds.

## Work log

- 2026-12-01. Located the repo and checked build and prior-release notes. Created the plan and this tracker. Starting SoundCloud investigation with the provided artist and album.
- 2026-12-01. Spotify's current official development mode needs a Premium app owner and is limited to five allowlisted users. Android's official SDK controls the installed Spotify app. Linux web playback requires Premium. Sources are the [quota docs](https://developer.spotify.com/documentation/web-api/concepts/quota-modes), [Android SDK](https://developer.spotify.com/documentation/android/tutorials/getting-started), and [Web Playback SDK](https://developer.spotify.com/documentation/web-playback-sdk/tutorials/getting-started). Check what the repo already implements before choosing the 0.2.0 path.
