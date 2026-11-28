# HANDSOFF — Sonora (2026-10-10 session)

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
