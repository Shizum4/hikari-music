#!/usr/bin/env bash
# Install Hikari Music for this user (docs/UPDATES.md).
#
#   scripts/install-linux.sh          from the repo: desktop/target/release/hikari-music + desktop/assets/linux
#   scripts/install-linux.sh DIR      from an extracted hikari-music-linux-x.y.z.tar.gz
#
# Installs the hub unit but does not enable or start it (Phase 3 does).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
if (( $# )); then
  bin="$1/hikari-music" assets="$1"
else
  bin="$root/desktop/target/release/hikari-music" assets="$root/desktop/assets/linux"
fi
[[ -x "$bin" ]] || { echo "no binary at $bin (build: cd desktop && RUSTFLAGS=\"\" cargo build --release -p sonora)" >&2; exit 1; }

data="${XDG_DATA_HOME:-$HOME/.local/share}"
# install replaces the file, plain cp fails with "Text file busy" while Hikari Music runs
install -Dm755 "$bin" "$HOME/.local/bin/hikari-music"
install -Dm644 "$assets/hikari-music.desktop" "$data/applications/hikari-music.desktop"
for png in "$assets"/icons/hicolor/*/apps/hikari-music.png; do
  size="$(basename "$(dirname "$(dirname "$png")")")"
  install -Dm644 "$png" "$data/icons/hicolor/$size/apps/hikari-music.png"
done
install -Dm644 "$assets/hikari-music.svg" "$data/icons/hicolor/scalable/apps/hikari-music.svg"
if command -v update-desktop-database >/dev/null; then
  update-desktop-database "$data/applications"
fi
# TODO(Phase 5): register as the https handler for music.youtube.com links (xdg-mime default hikari-music.desktop x-scheme-handler/https)

install -Dm644 "$root/deploy/hikari-music-hub.service" "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/hikari-music-hub.service"
systemctl --user daemon-reload
echo "installed $HOME/.local/bin/hikari-music"
