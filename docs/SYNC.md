# Sync

How the phone and the PC share each profile's library, and how Listen Together works. The
machine-readable contract (schemas, fixtures, reference merge) is in [`protocol/`](../protocol/README.md).
When this file and `protocol/` disagree, `protocol/check.py` is right.

## Direct library sync

Use **Settings → Sync with your PC → Direct library sync** on Android and Quest.
Generate a pairing code on one device and enter it for the intended library
profile on every other device. Each device can send and receive. Direct sync
runs while the app is open and exchanges library metadata, including deletes.
Downloaded audio files remain on each device.

On desktop, open Hikari Music on the profile you want to pair. Run
`hikari-music --pair-peer` and paste the same code at the prompt, then restart
the app. The command pairs the currently selected profile. If you need to
turn desktop pairing off, remove `peer-sync.json` from Hikari Music's per-user
configuration directory and restart the app. Run the command again to re-pair.

Devices discover each other on the same network if it allows device-to-device
traffic. If discovery is unavailable or you're using an existing private
mesh, add the other device's reachable address in the Android dialog, or pass
it after `--pair-peer` on desktop. Direct library sync uses TCP and UDP port
18797. Remote devices need a network route and overlapping online time.

Android uses direct library sync when PC sync is disconnected. Full account
modes still pause local library sync. The Listen Together and hub-based Hikari
Connect WebSockets continue to use the hub described below. Android Device
Connect has its own nearby playback pairing.

## PC sync model

Copied from Hikari (`~/Documents/oCode/Hikari/server/tubehaus_server.py`, its phone client
`android/common/src/app/tubehaus/data/ServerSync.kt`):

- The PC is the hub. `hikari-music --hub` (unit `hikari-music-hub.service`) owns the PC library
  and serves plain HTTP on port **8797**. No accounts, no tokens.
- The phone connects by address (Settings > Your data > Connect to your PC,
  `http://100.116.121.87:8797`), merges its current profile into the hub's, then polls every
  ~5 s while the app is in front.
- Only library data moves: likes, playlists, history, the download record, a few settings.
  Each device downloads its own files. Sync never downloads or deletes a file: the Library is
  virtual, and a file appears only when the user asks for one on that device.

One change from Hikari, on purpose. Hikari's phone queues single edits (`{k, item}`, `{k, drop}`)
and then replaces its whole library with the server's, and a first connect merges by "add, never
remove". That loses deletes made on a device that was offline (the old copy brings the item
back). Hikari Music sends the whole profile document instead, and both sides merge it with the
same per-item last-writer-wins rule with tombstones. No queue: the document itself carries the
pending changes, and merging is safe to repeat.

## Virtual library

Copied from Shiori: an item can be in the Library without a file. Liking a song, following a
playlist or liking an album lists its songs immediately and downloads nothing. The Library
shows the metadata the document carries; playing an entry without a file streams it. A Download
action on a song, album, playlist or artist fetches files for that device only, and Remove
download drops them. A download outlives an unlike, and an unlike never deletes a file that was
downloaded on purpose.

The "download when liked" and "download saved collections" toggles on the phone are opt-in and
off by default. Even with them on, a hub merge never starts a download.

## Documents

One **profile document** per profile (`protocol/schema/profile-doc.json`):

```json
{
  "v": 1,
  "profile":  {"id": "<uuid>", "name": "Shizu", "photo": "", "at": 1764370000000},
  "likes":    {"songs": {}, "albums": {}, "playlists": {}, "artists": {}},
  "playlists": {},
  "history":  [],
  "downloads": {},
  "settings": {}
}
```

- `at` everywhere is Unix epoch **milliseconds** of the last change to that entry.
- **Track** (a song): `{source, id, title, artist, album?, duration, cover?}`. `source` is `yt`
  (id = 11-char video id) or `sc` (id = numeric SoundCloud track id, urn `soundcloud:tracks:<id>`).
  `duration` is whole seconds, 0 when unknown. Title, artist, album and cover are for display
  only. Its **key** is `source:id`, for example `yt:dQw4w9WgXcQ`, `sc:1234567890`.
- **Ref** (an album, artist or someone else's playlist): `{source, id, title, subtitle?, cover?}`,
  key `source:id` with the browse id (`MPREb_...`, `UC...`, `VL...`) or the numeric SoundCloud id.
- `likes.songs`, `likes.albums`, `likes.playlists`, `likes.artists` and `downloads` are maps
  `key -> {at, item}`. Unliking writes a **tombstone** `key -> {at, deleted: true}`, it never
  removes the key.
- `playlists` are the profile's own playlists, `id -> {at, name, items: [track...], keepInSync,
  sourceId?}` or a tombstone. Playlist ids are random (`[A-Za-z0-9_-]{1,64}`, made by the device
  that created it). `items` is the order the user sees. `keepInSync` means new songs in the remote
  playlist `sourceId` (`yt:PL...`, `sc:...`) get added and downloaded.
- `history` is play events `{id, at, track}`, newest first, at most 5000. `id` is random, made
  when the play starts, so the same song played twice is two events.
- `downloads` records the songs this profile explicitly downloaded on some device, never the
  files. It is a record, not a trigger: a device that merges it applies nothing. Liking an album
  or a playlist does not add songs here.
- `settings` that follow the user: `key -> {at, value}`, value a string, integer or boolean.
  Known keys: `unlikeAction` = `"delete"` (default) or `"keep"` (what unliking or removing from a
  playlist does to the downloaded file). Unknown keys are kept and merged, so a newer app can add
  some without breaking an older one.

## Merge rules

`merge(a, b)` (reference: `merge()` in `protocol/check.py`, ~30 lines; Kotlin and Rust copy it):

1. Only documents with the same `profile.id` are merged.
2. Every map entry (likes, downloads, playlists, settings) and the `profile` object is a
   last-writer-wins register. Keys on one side only are kept. For a key on both sides:
   the larger `at` wins, on equal `at` a tombstone wins, still equal: the one whose canonical
   JSON (keys sorted, compact, non-ASCII unescaped) is larger as UTF-8 bytes.
3. A playlist is **one** register: name, items, order and flags win or lose together. A reorder
   and an add made on two devices between syncs keep only the later one.
4. History is the union by event `id` (same id on both sides = one event, picked by rule 2),
   sorted by `at` then `id`, both descending, cut to the newest 5000.

This is commutative and idempotent: `merge(a, b) == merge(b, a)` and `merge(x, x) == x`. The
fixtures in `protocol/fixtures/merge/` check exactly that for add on both sides, delete vs edit,
tombstones, ties, playlist reorder, profile rename, history union and settings.

- shortcut: `at` comes from each device's clock (Hikari stamps time on the server), so a phone
  with a wrong clock can win or lose edits it should not. Fine on synced phones and PCs. Upgrade
  to a hybrid logical clock if it ever shows up.
- shortcut: tombstones are kept forever. They are tiny, upgrade to pruning (drop tombstones older
  than 90 days on the hub) if a profile document gets large.

## Profiles

Profiles are synced by their stable `id` (a UUID made once by the device that created the
profile), with `name` (1 to 40 chars) and `photo` (`""` or a `data:image/jpeg;base64,...` of at most
48000 chars, Hikari's limits). Phone and PC make profile ids independently, so connecting must
link them:

1. The phone asks `GET /api/health`, then `GET /api/profiles`.
2. The connect dialog shows the hub's profiles. The user links the phone's current profile to one
   of them (the phone takes that profile's `id` for its local document) or adds it as a new
   profile on the PC (the phone keeps its `id`).
3. The phone sends `POST /api/profiles/{id}/merge` and stores the answer.

The link is per phone profile. Renaming or changing the photo writes `profile.at` and follows
rule 2 like anything else. Deleting a profile is local to each device (no tombstone).

## Endpoints

All JSON, `Content-Type: application/json`, UTF-8. Errors are `{"error": "short reason"}`
(`error.json`) with a 4xx/5xx status.

| Method, path | Body | Answer |
|---|---|---|
| `GET /api/health` | | `{ok: true, app: "hikari-music", v: 1, version}` (`health.json`). Anything else: "not a Hikari Music PC" |
| `GET /api/profiles` | | `{profiles: [{id, name, photo, at, rev}]}` (`profiles.json`) |
| `GET /api/profiles/{id}` | | `{rev, doc}` (`doc-response.json`), 404 if the hub has no such profile |
| `POST /api/profiles/{id}/merge` | a profile document | the hub merges it into its copy (creating the profile if new), saves, answers `{rev, doc}` with the merged document. 400 if the body is invalid or `doc.profile.id` is not `{id}` |
| `GET /api/together` | | WebSocket upgrade, see Listen Together |
| `GET /api/connect` | | WebSocket upgrade, see Hikari Connect |

While the desktop is connected to a full Spotify account, the three profile endpoints answer
HTTP 409. Disconnecting the Spotify account resumes library sync on the next poll.

`rev` is opaque (for example a hash of the stored document): it changes whenever the hub's copy
of that profile changes, and only the hub makes it. The hub validates every body against the
schema before merging and refuses documents over 8 MiB.

## Polling

As Hikari's `ServerSync`: while the app is in front, every 5 s, plus right after a local change
(debounced 750 ms), after an import, and when the network comes back:

1. `GET /api/profiles`. If the current profile's `rev` equals the last one seen and nothing changed
   locally since the last merge, stop.
2. Otherwise `POST /api/profiles/{id}/merge` with the local document.
3. Set local = `merge(local, answer.doc)` (not a plain replace, so an edit made while the request
   was in flight survives), remember `answer.rev`.

In the background the phone only pushes its own changes (every 60 s at most). The PC app does
not poll: it is the hub, so its UI reads the hub's store directly.

## Listen Together

A room on the same hub and port, WebSocket at `ws://<hub>:8797/api/together`, every frame one
JSON object with a `type` (`protocol/schema/together.json`). Copied from Hikari's watch-together
rooms, moved from long polling to a socket.

Phone or PC to hub:

- `join {room, name, member?}`: `room: ""` opens a new room, else a 6-letter code. `member` (from
  an earlier `welcome`) rejoins after a dropped socket.
- `state {track, position, playing}`: play, pause, seek or a new track. `position` in ms.
- `queue {tracks, index}`: the shared queue changed.
- `chat {text}`: at most 300 chars. Optional in the UI.
- `leave {}`

Hub to everyone in the room:

- `welcome {room, member, now, members, state, queue, chat}`: answer to `join`, only to the joiner.
  `now` is the hub clock so the client can correct its own skew.
- `state {track, position, playing, at, by}`: the hub stamps `at` (hub ms when `position` was
  true) and `by` (sender's name). A client plays at `position + (hubNow - at)` while `playing`.
- `queue {tracks, index, by}`, `members {members}`, `chat {name, text, at}`
- `error {error}`: for example "That room is closed", "That room is full". The socket closes after
  a fatal one.

Limits, as Hikari: code from `ABCDEFGHJKLMNPQRSTUVWXYZ23456789`, 20 members per room, 200 rooms,
names at most 30 chars ("Guest" when empty, control chars and `<>` stripped), the last 50 chat
lines kept. Rooms live in memory only and close 30 minutes after the last member left. Nothing
about them is written to disk or synced.

## Hikari Connect

Spotify Connect for one profile: every device signed in to the same hub profile sees the others,
one of them plays, and any of them can steer it or move playback to another one (phone to PC, PC
to Quest, and back). There is no room code. The profile's sync id is the key. WebSocket at
`ws://<hub>:8797/api/connect`, every frame one JSON object with a `type`
(`protocol/schema/connect.json`, fixtures `protocol/fixtures/*/connect.*.json`). The hub keeps it
all in memory, like Listen Together rooms.

Device to hub:

- `hello {profile, device: {id, name, kind, version, canPlay}}`: the first frame. `profile` is the
  sync UUID (`doc.profile.id`), `id` is stable per install (`[A-Za-z0-9_-]{8,64}`, made once and
  kept, the PC stores it in `~/.local/state/hikari-music/connect-device`), `kind` is `pc`,
  `phone`, `quest` or `tv`, `name` at most 30 chars.
- `state {track, position, playing, volume, shuffle, repeat}`: this device's playback, sent on
  play, pause, seek, a new track, a volume, shuffle or repeat change, never on position ticks.
  `position` in ms, `volume` 0 to 100, `repeat` `off`, `all` or `one`.
- `queue {tracks, index}`: this device's queue (at most 500 tracks), `index` = the current track.
- `command {to, action, ...}`: ask device `to` to act. `action` is `play`, `pause`, `next`,
  `previous`, `seek {position}`, `volume {volume}`, `index {index}` (an entry of that device's
  last `queue`), `track {track}` (play this song now), or `add {tracks}` and `playnext {tracks}`
  (append or insert up to 500 tracks in order).
- `transfer {to}`: move the shared playback to device `to`, which may be the sender ("play it here").
  With `local: true`, the sender must be listening separately and send its current queue and state
  first. The target takes that queue, including when it already owns shared playback.
- `mode {separate}`: `true` lets the device play independently while remaining available as a
  transfer target. `false` rejoins the shared queue. The reconnecting client discards its local queue.
- `leave {}`

Hub to device:

- `welcome {device, now, devices, active, state, queue}`: answer to `hello`. `now` is the hub
  clock for skew, `devices` lists the profile's devices `{id, name, kind, version, canPlay, seen}`
  (`seen` = hub ms of its last frame), `active` is the playing device's id or null, `state` and
  `queue` are the last ones the active device sent, or null.
- `devices {devices, active}`: a device joined, left or expired, or the active device changed.
- `state {..., at, from}`, `queue {..., from}`: the active device's frames, to everyone else. As in
  Listen Together, a device shows `position + (hubNow - at)` while `playing`.
- `command {from, action, ...}`: only to its target.
- `play {from, state, queue}`: only to a transfer's target. `state` is already moved on to the hub
  clock and has `playing: true`.
- `joined {}`: the separate sender's target reported that it started the transferred track. The
  sender stops its separate playback, discards its local queue, and mirrors the target.
- `error {error}`: for example "That device is not connected", "Nothing is playing", "That
  device cannot play", "Too many devices on this profile". After an error that answers `hello` the
  socket closes.

Active device:

1. At most one per profile. A device becomes active by sending `state` with `playing: true`
   (the user pressed play there, a `command` made it play, or it took a transfer).
2. When the active device changes from A to B, the hub sends A `command {from: B, action:
   "pause"}`. Clients never decide this themselves.
3. Only the active device's `state` and `queue` are fanned out. A `state` with `playing: false`
   from a device that is not active is ignored (it is the old device's own pause after it lost
   playback). A `queue` from a device that is not active is kept for that device and goes out
   when it becomes active.
4. A device publishes while it is active or while it plays, nothing else.

Transfer: the controller sends `transfer {to}`. The hub sends the target `play` built from the
profile's last state and queue. The target starts that queue at that track, seeks to the position
once the track has loaded, keeps its own volume, and reports `state playing: true`. That makes it
active, so rule 2 pauses the source. Between the two the source keeps playing for a moment, as
Spotify does. Shuffle is not reapplied (the queue already comes in play order), repeat is.

Lifecycle and limits:

- A device is listed exactly while its socket is open. The hub pings every 30 s and drops a
  socket that has sent nothing (not even a pong) for 90 s, so a device that died without closing
  disappears within 90 s. A closed socket is removed at once.
- A `hello` with an id that is already connected replaces the old socket at once (a phone that
  changed networks must not wait 90 s for its half-open socket).
- When the active device goes, `active` becomes null and its last state is kept, paused where it
  was, with its queue. Any device can then `transfer` it to itself: "my phone died, continue on
  the PC". The profile's entry is forgotten when its last device leaves.
- The real limit: a phone or Quest is reachable only while the app or its media service keeps the
  socket open. A phone the system has frozen or killed is not listed and cannot be woken by the
  hub. Android must hold the socket in the playback service while it plays, and may close it
  when the app is in the background and paused.
- 20 devices per profile, 200 profiles. Nothing is written to disk or synced.

## Who may connect

Config `~/.config/hikari-music/hub.env`:

- `HIKARI_MUSIC_BIND=127.0.0.1,100.116.121.87,192.168.100.163` opens one listener per address
  on port 8797. Desktop Listen Together connects to `127.0.0.1:8797` by default. Restart the
  hub after adding the loopback address to an existing setup.
- `HIKARI_MUSIC_PEER=private`: accept any address that is not public (Python's
  `not ipaddress.ip_address(ip).is_global`, an IPv4-mapped IPv6 address unwrapped first): this
  machine, home Wi-Fi, Tailscale's 100.64.0.0/10. A single IP instead means only that device.
- The check runs when the connection is accepted (Hikari's `verify_request`): a refused peer gets
  its connection dropped, no HTTP answer. It covers the WebSocket too, same listener.
- ufw: allow 8797 from 192.168.100.0/24 and on `tailscale0`.

## Security

There are no accounts. Anyone who can reach port 8797 from home Wi-Fi or the tailnet can read and
change every profile's library, join any Listen Together room whose code they know, and see
and control every Hikari Connect device of any profile whose sync id they know (Connect adds no
new way in: same listener, same peer filter). The peer
filter keeps it off public addresses, nothing more. This is the same as Hikari today. Tell Shizu
again when setting the hub up.
