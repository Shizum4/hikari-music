# spotify-native

librespot, built as `libhikari_spotify.so` for the app's Spotify playback (the `Spotify-connected library` choice in setup).
Without it the app still works: songs just keep playing from YouTube.

Needs Rust with the Android targets (`rustup target add aarch64-linux-android`) and the NDK the app uses. Rust builds
are heavy: it builds one ABI with one job, so close other apps first on a small laptop.

```bash
spotify-native/build-android.sh "$ANDROID_HOME/ndk/27.0.12077973" app/src/main/jniLibs "$PWD/spotify-native/target" arm64-v8a
```

The `.so` lands in `app/src/main/jniLibs/<abi>/`, which Gradle packs into the APK on its own. It is not committed.
