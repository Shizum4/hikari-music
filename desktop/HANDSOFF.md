# HANDSOFF — Sonora (2026-10-10 session)

## Hikari Music 0.1.10 checkpoint (2026-12-01 JST)

**Published.** `scripts/publish.sh` ran to completion: 0.1.10 (versionCode 1010) is on
`Shizum4/hikari-music-updates` as `v0.1.10`, `latest.json` points at it, the release commit
`6d3be4a6` is pushed to `origin/main`, the PC binary + hub are installed and answer 0.1.10, and the
signed APK is installed on the POCO. Everything below is in `2762526c` and shipped.

The user asked to pause and save the work here. Prioritize Android fixes and
verification when resuming. The PC and hub changes support Connect in both
directions and the requested Linux installation.

- Implementation is committed as `2762526c` (Fix Android search, ordered downloads, and shared
  playback), followed by the handoff commit and `6d3be4a6` (Release 0.1.10) on `origin/main`.
  Publish, upload, install and push all completed.
- Android filters passive YouTube refresh failures out of the global snackbar.
  SoundCloud now looks up the public client ID in the current scripts and feeds
  it to the search and playback extractor. A second Explore tap opens Search
  with keyboard focus.
- Download All uses the presentation sort, skips files already saved, and
  shows progress in the collection header and song rows. Song menus no longer
  show the successful enqueue toast. ADB found the POCO crash in
  `HikariDownloadSettings.moveDownloads`. Android rejected a completion toast
  sent from `DefaultDispatcher-worker-11`. The patch sends UI updates and the
  toast on the main dispatcher.
- Connect sends song picks and Play next to the active linked device. Reconnect
  discards the separate device's local queue. Move playback to sends the local
  queue to the selected target, which replaces its queue, and rejoins the source
  after the target reports playback. The picker keeps the move and mode actions.

Verified 64 Android unit tests, 136 Rust tests, and 67 protocol fixtures.
On an Android 15 emulator, the new code focused Search on the second Explore
tap, found SoundCloud artists and albums, opened a 17-track SoundCloud album,
downloaded a track from its three-dot menu, showed its checkmark, and moved its
file from Music/Hikari into app storage without crashing. The hub test covers
three devices and a transfer to an already active device. Full playlist progress
and cross-device playback still need device checks. The Rust formatter reports
existing differences in the workspace. Android lint was queued and stopped
before it ran.

Resume with `scripts/publish.sh` to build, sign, publish, and push 0.1.10.
Use the repo's existing build lock and one Cargo job on this PC. Run
`scripts/install-linux.sh` afterward and restart the user hub. The desktop
player was playing during this session. Check its status before relaunching it.
The temporary Android emulator was stopped and its files are under
`/home/takefumi/.cache/hikari-music-010-avd.z8RS36`.

## Local Rust build cache

At the end of a development session that ran a Cargo build, measure
`target/debug/incremental` with `du -s -B1`. If it is at least 10 GiB, clear that directory
after Cargo and rustc have exited. Verify the path resolves inside this checkout,
is ignored by Git, and contains no tracked files before removing it. The cache
is rebuilt on the next compile. Keep the rest of `target`, including executables
and release bundles.

The Codex automation **Prune oversized Rust build caches** checks this same
directory weekly on this PC, using the same size and build-activity checks.

## 1. Tall playlist row covers (shipped in working tree, uncommitted)

* Problem: tall two-line roomy rows (`PLAYLIST_COLUMNS_TALL`, playlist
  detail section) drew 34px covers in ~73px rows.
* `crates/ui/src/metrics.rs`: new `thumb_large` metric, derived from the
  roomy row height (`row * 1.75 - 4`, currently ~70px) so it scales with
  font size. Standard `thumb` (34px) untouched.
* `crates/ui/src/table/layout.rs`: new `Width::ThumbLarge` + const
  `ColumnSpec::artwork_large` (same `"cover"` key, so saved layouts still
  apply); handled in `natural`/`floor`/`comfort`/`elastic`/`stretch`
  everywhere `Width::Thumb` is matched.
* `crates/ui/src/table/mod.rs`: skeleton uses `thumb_large` for the new width.
* `crates/views/src/shared/cells.rs`: `Thumb` gained `large` flag +
  `artwork_large()` cell.
* `crates/views/src/shared/tracks/columns.rs` + `mod.rs`:
  `PLAYLIST_COLUMNS_TALL` uses `COVER_LARGE`; `cell()` picks
  `artwork_large` when the source is `roomy`.
* History: first cut was `- 16` (~58px); user wants the art nearly
  edge-to-edge ("mere pixels from the borders"), so now `- 4`.
* NOTE: the tree already held unrelated uncommitted work underneath
  (roomy rows/delegate themselves, downloads status, shelves paging,
  tag_editor deletion, etc.). My hunks sit on top; don't revert blindly.
* Verify: `RUSTFLAGS="" cargo check --workspace`, `clippy --all-targets`,
  `cargo fmt --check`, `cargo test --workspace` — all green.

## 2. Standing instructions (every Sonora session from here on)

* Build with `RUSTFLAGS=""` — `.cargo/config.toml` wants mold, which is
  not on PATH here, or linking fails with `cannot find 'ld'`.
* `~/.cargo/bin/sonora` is a SYMLINK to
  `/home/takefumi/Documents/oCode/Sonora/target/debug/sonora` (done
  2026-10-10). The `sonora.desktop` entry execs that path, so every
  rebuild is instantly what the icon/terminal launches. Never replace
  it with a copied binary again; `cargo install` would — re-link after.
* After finishing ANY build, relaunch the app so the user lands on the
  newest binary: `setsid nohup ~/.cargo/bin/sonora >/tmp/opencode/sonora.log 2>&1 < /dev/null &`
  then `pgrep -f cargo/bin/sonora`. Bare background-shell launches get
  reaped (`Shell.NotFoundError`); setsid survives.

## 3. ~40min SIGSEGV fix (in working tree, uncommitted, NEEDS RELAUNCH)

* Symptom: app died with SIGSEGV after roughly 40min open. Twelve
  coredumps on 2026-10-10, all `SEGV_MAPERR` inside `ld.so` during
  `dlopen`, crashing thread always
  `sonora::memory::Held::open <- shed <- watch`.
* Root cause: `shed()` in `crates/sonora/src/memory.rs` ran every 10min
  (`SHED_EVERY`, after sheds at 5s/15s/60s, so the 4th periodic shed
  lands near 40min) and called `dlopen(RTLD_NOLOAD)` + `dlclose` on GPU
  driver libs from a background thread, racing other threads in the
  loader. It also `MADV_DONTNEED`'d the app's own executable pages,
  which cannot fault back if the binary was replaced mid-run (one dump
  shows `sonora (deleted)`).
* Fix (memory.rs only, net deletion): `Held`, `driver()` and both
  `DONTNEED` branches are gone. `shed()` now `MADV_PAGEOUT`s every
  clean read-only file mapping. Nothing is discarded, no loader calls.
* Verify: `RUSTFLAGS="" cargo check/clippy/test --package sonora` green,
  `nm` shows zero `Held`/`driver` symbols in the fresh binary.
* STATUS 2026-10-10 ~16:49 JST: binary rebuilt (`target/debug/sonora`,
  which `~/.cargo/bin/sonora` symlinks to). The 16:49 crash was the
  STALE 12:29 binary, same old stack. Fix is live only after relaunch
  per section 2 above. If it crashes again on the new build, pull
  `coredumpctl info <pid>` and check whether the stack changed.
* STATUS 2026-10-11 15:40 JST: fix HOLDING. Zero new sonora coredumps
  since the 16:49 stale-binary crash (~23h). App relaunched 14:05 JST
  on the fixed 16:49 binary (pid 217619, via the symlink) and has been
  up 94min with no crash — past the old ~40min shed window, first
  live confirmation. Source still clean (`memory.rs`: no `Held` /
  `driver`, `MADV_PAGEOUT` only). Unrelated Xorg/sddm dumps at 13:58
  JST today (uid 958) are not ours.
