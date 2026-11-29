# In-app updates (Android: POCO, Meta Quest; Linux PC)

Publish from the PC, and every installed Hikari Music can update itself from Settings > Updates or the
banner on Home. Every release ships for both platforms under one version.

```sh
scripts/publish.sh -n "what changed"      # bump, build, upload, write latest.json, commit "Release x.y.z", push
scripts/publish.sh -d -n "what changed"   # dry run: every step, the rewritten version lines and latest.json
```

Every push to the main repo gets a publish and its "Release x.y.z" commit.

## Version

`scripts/VERSION` (`x.y.z`) is the source of truth. `publish.sh` bumps the patch and rewrites exactly
these lines in place (`bump()` in the script fails the release if one is not found):

| File | Line | Read by |
|---|---|---|
| `scripts/VERSION` | the whole file | `publish.sh`, desktop updater and Settings |
| `android/gradle.properties` | `appVersion=x.y.z` | `versionName = appVersion` in `androidApp/build.gradle.kts` |
| `android/androidApp/build.gradle.kts` | `        versionCode = N` | Android, `N = major*1000000 + minor*1000 + patch` (0.1.1 gives 1001) |
| `desktop/Cargo.toml` | first `version = "x.y.z"` (`[workspace.package]`) | `crates/sonora` (`version.workspace = true`), so `CARGO_PKG_VERSION` |

The build refreshes `desktop/Cargo.lock`, which goes into the release commit too.

## How it works

1. `publish.sh` builds the PC app first (`cd desktop && cargo build --release -p sonora`), so a broken
   desktop build stops the release before any upload. Any failure before the feed is written puts the old
   version lines back, so the next run reuses the number.
2. It runs `scripts/android.sh` (release). The APK is signed with the release key and checked with
   `apksigner` against that key's certificate.
3. It uploads `hikari-music-x.y.z.apk` and `hikari-music-linux-x.y.z.tar.gz` to a public GitHub release
   `vx.y.z` in `Shizum4/hikari-music-updates`, alongside the matching `hikari-music-source-x.y.z.tar.gz`. The source archive
   includes both apps, their license notices and build scripts. The publisher downloads all three
   assets without credentials and verifies their SHA-256 hashes.
4. It writes `latest.json` to the secret gist with `gh gist edit`:
   `{version, versionCode, url, notes, date, linux: {url, sha256}}`. Android reads the top fields, the
   PC app reads `linux`.
5. It commits "Release x.y.z" (only the version files and `Cargo.lock`) and pushes.

## Linux PC

- The tarball is flat: `hikari-music`, `hikari-music.desktop`, `hikari-music.svg`, `icons/hicolor/*/apps/`. It also includes `scripts/install-linux.sh` and the hub unit.
- In **Settings → Updates**, use **Check for updates** or leave the startup check enabled.
  An update notice appears when a newer version is available. The updater checks the Hikari
  Music release URL and SHA-256, then atomically replaces `~/.local/bin/hikari-music` and keeps
  the previous binary as `hikari-music.bak`. It runs
  `systemctl --user try-restart hikari-music-hub` and offers **Restart now**.
- **Restore backup** swaps the two binaries. If the new app cannot start, the same backup is
  available alongside the installed binary for manual recovery. Builds launched from a source
  tree show **Running from source** and disable update actions.
- Each Linux release contains one architecture. The updater checks that the downloaded binary
  matches the architecture it is running on.
- First install: `scripts/install-linux.sh` (from the repo after a build) or
  run `scripts/install-linux.sh .` from the extracted tarball directory. It uses `install -m755` (plain cp fails with
  "Text file busy" while the app runs), adds the .desktop file and icons, and installs
  `deploy/hikari-music-hub.service` without enabling it.

## Android

- `scripts/android.sh [--debug] [--install poco|quest|SERIAL ...]` builds, then `adb install -r` and launches
  on each device. `poco` (100.102.217.125) and `quest` (100.77.120.113) are adb over Wi-Fi on the tailnet,
  port 5555, connected first. HyperOS can refuse `adb install` until "Install via USB" is allowed on the phone.
- Signing: `android.sh` reads `~/.local/share/hikari-music-keys/keystore.properties` and exports
  `KEYSTORE_PATH`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, `KEY_PASSWORD`, which `androidApp/build.gradle.kts`
  already reads (release is unsigned when any is missing, and the script then stops).

## Why a gist for latest.json

A secret gist gives installed builds one stable URL for release metadata:
`https://gist.githubusercontent.com/Shizum4/4b2644feace011a640e749450235ad33/raw/latest.json` always
serves the newest revision without auth. GitHub caches it for up to 5 minutes, so a device can take a few
minutes to see a new release. Until the first publish it holds `{"version":"0.0.0"}`.

## Limits

- Android only installs an update signed with the same key (`~/.local/share/hikari-music-keys/release.jks`,
  outside the repo, never committed). Losing that key means uninstalling Hikari Music on every device.
  Back it up.
- Builds from before the updater cannot update themselves: install the first one with adb.
