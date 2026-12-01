#!/usr/bin/env bash
# Publish a new Android + Linux build that every installed Hikari Music can update to (docs/UPDATES.md).
#
#   scripts/publish.sh -n "what changed"         bump patch, build, upload, point latest.json at it, commit + push
#   scripts/publish.sh -d -n "what changed"      dry run: show every step and the rewritten version lines, change nothing
#   -H "icon|title|text" (repeatable)            a highlight for the update splash and the What's new card
#                                                (icons: sync devices download library search design update music together)
#
# Needs: everything scripts/android.sh needs, plus cargo, curl, jq and authenticated gh.
set -Eeuo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
gist="4b2644feace011a640e749450235ad33" # the PC and Android updaters read its raw latest.json
release_repo="${HIKARI_MUSIC_RELEASE_REPO:-Shizum4/hikari-music-updates}"
dry=0
notes=""
highlights=()
target_version=""
while (( $# )); do
  case "$1" in
    -d|--dry-run) dry=1 ;;
    -n|--notes) notes="$2"; shift ;;
    -H|--highlight) highlights+=("$2"); shift ;;
    -v|--version) target_version="$2"; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done
[[ -n "$notes" ]] || { echo 'usage: scripts/publish.sh [-d] [-v x.y.z] -n "what changed"' >&2; exit 2; }
for h in "${highlights[@]}"; do # icon|title|text: a highlight without a title would show as a blank line
  IFS='|' read -r _ title _ <<<"$h"
  [[ -n "$title" ]] || { echo "highlight has no title: $h (use -H \"icon|title|text\")" >&2; exit 2; }
done

old="$(<"$root/scripts/VERSION")"
[[ "$old" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "scripts/VERSION is not x.y.z: $old" >&2; exit 1; }
if [[ -n "$target_version" ]]; then
  [[ "$target_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "bad version: $target_version" >&2; exit 1; }
  new="$target_version"
else
  IFS=. read -r major minor patch <<<"$old"
  new="$major.$minor.$((patch + 1))"
fi
IFS=. read -r major minor patch <<<"$new"
code=$(( major * 1000000 + minor * 1000 + patch ))

# The only lines a release rewrites (scripts/VERSION is the source of truth):
files=(scripts/VERSION android/gradle.properties android/androidApp/build.gradle.kts desktop/Cargo.toml)
bump() { # repo-shaped dir: rewrite the version in each of $files, fail if a line is missing
  printf '%s\n' "$new" > "$1/scripts/VERSION"
  sed -i "s/^appVersion=.*/appVersion=$new/" "$1/android/gradle.properties"   # versionName = appVersion
  sed -i -E "s/^( +versionCode = )[0-9]+$/\1$code/" "$1/android/androidApp/build.gradle.kts"
  sed -i "0,/^version = \".*\"$/s//version = \"$new\"/" "$1/desktop/Cargo.toml" # [workspace.package], sonora inherits it
  grep -qx "appVersion=$new" "$1/android/gradle.properties" &&
    grep -qE "^ +versionCode = $code$" "$1/android/androidApp/build.gradle.kts" &&
    grep -qx "version = \"$new\"" "$1/desktop/Cargo.toml" ||
    { echo "a version line was not rewritten, see bump() in scripts/publish.sh" >&2; return 1; }
}

latest() { # apk url, linux url, linux sha256 -> latest.json (Android reads the top fields, the PC app `linux`)
  local lights
  lights="$(printf '%s\n' "${highlights[@]}" | jq -R -s -c \
    'split("\n") | map(select(length > 0) | split("|") | {icon: .[0], title: .[1], text: (.[2] // "")})')"
  jq -n --arg v "$new" --argjson c "$code" --arg u "$1" --arg n "$notes" --arg d "$(date -u +%FT%TZ)" \
    --arg lu "$2" --arg ls "$3" --argjson h "$lights" \
    '{version: $v, versionCode: $c, url: $u, notes: $n, date: $d, highlights: $h, linux: {url: $lu, sha256: $ls}}'
}

base="https://github.com/$release_repo/releases/download/v$new"
asset="hikari-music-$new.apk"
linux="hikari-music-linux-$new.tar.gz"
source="hikari-music-source-$new.tar.gz"
echo "Hikari Music $old -> $new (versionCode $code)"
if (( dry )); then
  tmp="$(mktemp -d)"
  trap 'rm -rf -- "$tmp"' EXIT
  for f in "${files[@]}"; do install -D "$root/$f" "$tmp/a/$f"; install -D "$root/$f" "$tmp/b/$f"; done
  bump "$tmp/b"
  (cd "$tmp" && diff -ru a b) || true
  echo "would run: cd desktop && cargo build --release -p sonora (a failure stops here, version restored)"
  echo "would pack: $linux = hikari-music + desktop/assets/linux (.desktop, svg, icons/) + installer + hub unit"
  echo "would run: scripts/android.sh (release, signed with ~/.local/share/hikari-music-keys/release.jks)"
  echo "would upload: $asset, $linux and $source to $release_repo, release v$new, then download all three and check sha256"
  echo "would write to gist $gist:"
  latest "$base/$asset" "$base/$linux" "<sha256>"
  echo "would commit 'Release $new' (${files[*]} desktop/Cargo.lock) and git push"
  exit 0
fi

cd "$root"
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
  echo "Commit all tracked changes before publishing so the source archive matches the build." >&2
  exit 1
fi
if git ls-files --stage | awk '$1 == 160000 { found=1 } END { exit !found }'; then
  echo "Vendor git submodules before publishing the source archive." >&2
  exit 1
fi

[[ "$(gh repo view "$release_repo" --json visibility --jq .visibility)" == PUBLIC ]] || {
  echo "$release_repo must be public: devices download without credentials." >&2
  exit 1
}

# a failed build or upload puts the old version back, so the next run reuses the number
bak="$(mktemp -d)"
for f in "${files[@]}" desktop/Cargo.lock; do install -D "$root/$f" "$bak/$f"; done
trap 'cp -r "$bak/." "$root/"; echo "failed: version back to $old" >&2' ERR
bump "$root"

# Linux first: a broken desktop build stops the release before anything is uploaded
(cd "$root/desktop" && RUSTFLAGS="--remap-path-prefix=$HOME=~" cargo build --release -p sonora)
"$root/scripts/android.sh"

dir="$(mktemp -d)"
trap 'rm -rf -- "$dir" "$bak"' EXIT
cp "$root/android/androidApp/build/outputs/apk/release/androidApp-release.apk" "$dir/$asset"
# flat layout: scripts/install-linux.sh DIR installs an extracted tarball, the PC updater swaps hikari-music
tar -czf "$dir/$linux" -C "$root/desktop/assets/linux" hikari-music.desktop hikari-music.svg icons \
  -C "$root/desktop/target/release" hikari-music \
  -C "$root" scripts/install-linux.sh deploy/hikari-music-hub.service
# Snapshot HEAD with the exact version files used by the build, using a separate index.
export GIT_INDEX_FILE="$dir/source-index"
git read-tree HEAD
git add -- "${files[@]}" desktop/Cargo.lock
# Local planning and handoff notes are unrelated to rebuilding the apps.
git rm --cached --ignore-unmatch -q -- docs/AGENT_BRIEF.md docs/HANDOFF.md docs/PLAN.md desktop/HANDSOFF.md
git archive --format=tar.gz --mtime="$(git show -s --format=%cI HEAD)" \
  --prefix="hikari-music-$new/" -o "$dir/$source" "$(git write-tree)"
unset GIT_INDEX_FILE
if ! gh release view "v$new" --repo "$release_repo" >/dev/null 2>&1; then
  gh release create "v$new" "$dir/$asset" "$dir/$linux" "$dir/$source" --repo "$release_repo" --title "Hikari Music $new" --notes "$notes"
fi
check() { # local file, published url: the download must be byte for byte what was built
  local actual
  actual="$(curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 --max-time 300 "$2" | sha256sum | cut -d ' ' -f 1)"
  [[ "$actual" == "$(sha256sum "$1" | cut -d ' ' -f 1)" ]] || { echo "Published $(basename "$1") does not match the local build." >&2; false; }
}
check "$dir/$asset" "$base/$asset"
check "$dir/$linux" "$base/$linux"
check "$dir/$source" "$base/$source"
latest "$base/$asset" "$base/$linux" "$(sha256sum "$dir/$linux" | cut -d ' ' -f 1)" > "$dir/latest.json"
gh gist edit "$gist" --filename latest.json "$dir/latest.json"
trap - ERR
echo "published $new: $base/$asset"

git -C "$root" add -- "${files[@]}" desktop/Cargo.lock
git -C "$root" commit -m "Release $new" -- "${files[@]}" desktop/Cargo.lock
git -C "$root" push
