#!/usr/bin/env bash
# Build the Android app and optionally install + launch it on devices.
#
#   scripts/android.sh                         build the signed release APK
#   scripts/android.sh --debug                 build the debug APK instead
#   scripts/android.sh --install poco          build, adb install on the POCO, launch
#   scripts/android.sh --install quest --install SERIAL   several devices; SERIAL as in `adb devices`
#
# poco / quest are adb over Wi-Fi on the tailnet (port 5555), connected first.
# Needs: Android SDK in ~/Android/Sdk, Temurin JDK 25 in ~/.gradle/jdks, keytool.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
variant=release
devices=()
while (( $# )); do
  case "$1" in
    --debug) variant=debug ;;
    --install) devices+=("$2"); shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
J="${JAVA_HOME:-$HOME/.gradle/jdks/jdk-25.0.5.1+2}"
export JAVA_HOME="$J" PATH="$J/bin:$ANDROID_HOME/platform-tools:$PATH"

# Release signing key, created once and kept outside the repo. Losing it means uninstalling on every device.
keys="${HIKARI_MUSIC_KEYS:-$HOME/.local/share/hikari-music-keys}"
if [[ ! -f "$keys/release.jks" ]]; then
  mkdir -p "$keys" && chmod 700 "$keys"
  pass="$(head -c 24 /dev/urandom | base64 | tr -dc 'A-Za-z0-9')"
  keytool -genkeypair -keystore "$keys/release.jks" -alias hikari-music -keyalg RSA -keysize 4096 \
    -validity 36500 -storepass "$pass" -keypass "$pass" -dname "CN=Hikari Music" >/dev/null
  printf 'keyAlias=hikari-music\npassword=%s\nstoreFile=%s\n' "$pass" "$keys/release.jks" > "$keys/keystore.properties"
  chmod 600 "$keys/keystore.properties" "$keys/release.jks"
fi
prop() { sed -n "s/^$1=//p" "$keys/keystore.properties"; }
# androidApp/build.gradle.kts reads these four and signs release only when all are set
KEYSTORE_PATH="$(prop storeFile)" KEYSTORE_PASSWORD="$(prop password)" KEY_ALIAS="$(prop keyAlias)"
export KEYSTORE_PATH KEYSTORE_PASSWORD KEY_ALIAS KEY_PASSWORD="$KEYSTORE_PASSWORD"

task="assemble${variant^}"
(cd "$root/android" && ./gradlew -Dorg.gradle.java.installations.auto-detect=false \
  -Dorg.gradle.java.installations.paths="$J" ":androidApp:$task")

apk="$root/android/androidApp/build/outputs/apk/$variant/androidApp-$variant.apk"
[[ -f "$apk" ]] || { echo "no $apk (release unsigned? check the KEYSTORE_* variables)" >&2; exit 1; }
pkg=io.github.shizum4.hikarimusic
if [[ "$variant" == release ]]; then
  # an APK signed with any other key cannot update installed builds
  signer="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)/apksigner"
  want="$(keytool -list -v -keystore "$KEYSTORE_PATH" -storepass "$KEYSTORE_PASSWORD" -alias "$KEY_ALIAS" \
    | sed -n 's/.*SHA256: //p' | tr -d ':' | tr 'A-F' 'a-f')"
  certs="$("$signer" verify --print-certs "$apk" 2>/dev/null)"
  [[ "$certs" == *"SHA-256 digest: $want"* ]] || { echo "$apk is not signed with $KEYSTORE_PATH" >&2; exit 1; }
else
  pkg="$pkg.debug"
fi
echo "APK: $apk ($(du -h "$apk" | cut -f1))"

for dev in "${devices[@]}"; do
  case "$dev" in
    poco) dev=100.102.217.125:5555 ;;
    quest) dev=100.77.120.113:5555 ;;
  esac
  [[ "$dev" == *:* ]] && adb connect "$dev" >/dev/null
  echo "installing on $dev"
  adb -s "$dev" install -r "$apk"
  adb -s "$dev" shell monkey -p "$pkg" -c android.intent.category.LAUNCHER 1 >/dev/null
done
