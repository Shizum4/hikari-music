# Install on Android

## Requirements and download

Use Android 7 or later (API 24). Use the signed universal APK from
[Hikari Music releases](https://github.com/Shizum4/hikari-music-updates/releases).
The release app ID is `io.github.shizum4.hikarimusic`. Debug builds use the `.debug` suffix.

## Install and verify

1. Open the APK and allow installation from that browser or file manager when Android prompts.
2. Install, then remove that installation permission if no longer needed.
3. Complete onboarding and check the version in Settings.
4. Play audio, lock the screen and check the system playback controls.

## Android Auto

Complete onboarding first; playback services remain disabled until it finishes. Sideloaded media apps may also need Android Auto's developer **Unknown sources** setting, separate from Android's APK installation permission. Follow [Google's car-app testing instructions](https://developer.android.com/training/cars/testing#unknown-sources), then check Android Auto's Customize launcher list.

If the app is missing, report the phone/OS, Android Auto and app versions, package source and launcher-list state. If it appears but cannot browse, collect logs and see [service binding](../android-startup.md#service-binding).

## Update and uninstall

[Export a backup](README.md#before-updating-or-uninstalling). Install an APK with the same app ID and signing key over the existing app. Debug and release builds do not update each other.

Open **Settings > Updates** or tap the update banner on Home. Download the update, tap **Install**,
and confirm in the Android package installer. Android may first ask you to allow installs from Hikari
Music. Check the version in Settings after reopening the app.

Release builds read the [Hikari Music feed](../../../docs/UPDATES.md). Before offering installation,
the updater checks the version and release URL, verifies the download against GitHub's published APK
size and SHA-256, and checks the package ID, version code and signer against the installed app.
Debug, benchmark and Izzy builds leave the in-app updater disabled.

Uninstalling removes private settings, library and downloads. Exported shared-storage files can remain. Preserve those files and backups before deleting data.

## Common problems

For parsing or installation failure, check the package checksum, Android requirement, app ID and signing key. For startup failure, record the exact build and device and use [crash recovery](../crash-recovery.md). Do not clear storage as a first step when a backup is still possible.
