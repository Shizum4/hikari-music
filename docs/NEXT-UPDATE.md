# For the next update

Things that were left out of 0.3.0 on purpose, so they are not forgotten.

- **Spotify and SoundCloud links on the desktop app.** The phone opens `open.spotify.com`, `spotify.link` and
  `soundcloud.com` links straight in Hikari Music (see `phone/.../MainActivity.kt`, `IncomingLinks.kt` and the
  intent filter in the manifest). The PC does not register as a handler for them yet. It needs the same two
  jobs, a SoundCloud link that plays the track or opens its page, and a Spotify link matched to YouTube Music
  songs and played, using Spotify's own playback when the account is linked. A website link cannot be claimed
  as a handler on Linux, so start with a paste-a-link box and the single-instance socket (`instance.rs`)
  that hands a link to a running window.
- A Spotify song that is not on YouTube Music still cannot be played, even with Spotify linked.
- A playable "Spotify only" song entry, so linked users keep those songs too.
