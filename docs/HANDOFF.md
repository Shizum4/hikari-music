# Hikari Music: Handoff

Updated 2026-11-29, end of Phase 0 (bootstrap). PLAN.md is the source of truth.

## State

- Repo `Shizum4/hikari-music` (private). `main` = plan + both subtrees + Phase 0 work.
- `android/` = Metrolist subtree (upstream `main`, history kept), Android only.
- `desktop/` = Sonora subtree (Sonora `local-work`, history kept).
- Phase 0 was done in two worktrees, branches `p0-android` and `p0-desktop`, merged into main.
  The worktrees `../hm-android` and `../hm-desktop` can be removed with `git worktree remove`.
- Beads (stealth) issues HikariMusic-7ov (android) and HikariMusic-b5a (desktop) are closed.

## Commits

| Hash | What |
|---|---|
| 1937fb1 | Plan |
| (subtree) | Add desktop/ from Sonora local-work (Sonora a6248cc9 = HANDSOFF commit) |
| 01938ce7 | Add android/ from Metrolist main |
| 052194da | desktop: remove Spotify, Apple, Deezer, Subsonic, Binimum, webview, widevine |
| e6756e44 | desktop: strip YouTube sign-in, guest only |
| 70cc90d3 | desktop: rename to Hikari Music |
| 5d46475c | desktop: placeholder icon |
| e5f40e73 | desktop: drop Sign out action, last sonora strings |
| 26edfa98 | android: vendor libopus + metroproto (subtree left empty gitlinks) |
| 8d11834e | android: rename to Hikari Music |
| 81ec5efc | android: placeholder launcher icon |
| cc6e006e | android: drop desktop and iOS targets |
| 7baf2623 | android: remove YouTube sign-in |
| bc954d99 | android: AMOLED pure black only |
| fa3a7eac | android: tests for removed code dropped, ktlint |

Tests do not compile between 7baf2623 and fa3a7eac (bisect note).

## Build and run: Android

Needs JDK 25 (root build.gradle.kts requires >= 25.0.5.1, so the plan's Java 21 line
is wrong for Metrolist). Temurin 25.0.5.1 is in `~/.gradle/jdks`. `~/.jdks/loom-ea-25` gets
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
```

- Bin `hikari-music` (crate dir still `crates/sonora`). Dirs `~/.config|.local/share|.cache|.local/state/hikari-music`,
  downloads `~/Music/Hikari`, MPRIS `org.mpris.MediaPlayer2.hikari-music`, socket `@hikari-music.sock`.
  strace showed zero access to Sonora paths and to `~/.local/state/hikari`.
- Cold start ~0.73 s to window mapped.
- **Idle RAM (72 s, nothing playing): RSS 264 MiB, PSS 254 MiB, anon 66 MiB. Target ~80 MB: missed.**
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

- Android: Metrolist strings ("Welcome to Metrolist", About, onboarding "bring your account"),
  tv_banner, `metrolist://` filters, Sentry in release builds reports to Metrolist's org (give release
  the no-op reporter), widgets follow system colours, import flows (Spotify etc.) are WebView screens.
- PC: packaging/CI (flatpak, nix, .github, Windows/macOS) still Sonora and broken by the bin rename,
  Discord app id is Sonora's (off by default), pl/cs translations, no .desktop/icon installed yet,
  no playback test done, `login-*` strings unused.
- Link handling (added to PLAN.md, Phase 5): upstream Sonora branch `upstream/feat/open-links`
  is worth reading first.
