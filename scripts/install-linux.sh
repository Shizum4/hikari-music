#!/usr/bin/env bash
# Install Hikari Music for this user (docs/UPDATES.md).
#
#   scripts/install-linux.sh          from the repo: desktop/target/release/hikari-music + desktop/assets/linux
#   scripts/install-linux.sh DIR      from an extracted hikari-music-linux-x.y.z.tar.gz
#
# Add --https-handler before DIR to route music links from other apps.
# Installs the hub unit but does not enable or start it (Phase 3 does).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
https_handler=0
if [[ "${1:-}" == --https-handler ]]; then
  https_handler=1
  shift
fi
if (( $# > 1 )); then
  echo "usage: scripts/install-linux.sh [--https-handler] [DIR]" >&2
  exit 2
fi
if (( $# )); then
  bin="$1/hikari-music" assets="$1"
else
  bin="$root/desktop/target/release/hikari-music" assets="$root/desktop/assets/linux"
fi
[[ -x "$bin" ]] || { echo "no binary at $bin (build: cd desktop && RUSTFLAGS=\"\" cargo build --release -p sonora)" >&2; exit 1; }

data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
# install replaces the file, plain cp fails with "Text file busy" while Hikari Music runs
install -Dm755 "$bin" "$HOME/.local/bin/hikari-music"
install -Dm644 "$assets/hikari-music.desktop" "$data/applications/hikari-music.desktop"
# A machine that routes a systemd slice around its VPN (YouTube bot-checks VPN IPs) starts the
# app inside that slice: touch ~/.config/hikari-music/novpn-slice and write the slice name in it.
if [[ -s "$config/hikari-music/novpn-slice" ]]; then
  slice="$(tr -dc 'A-Za-z0-9_.-' < "$config/hikari-music/novpn-slice")"
  sed -i "s|^Exec=hikari-music |Exec=systemd-run --user --scope --quiet --slice=$slice hikari-music |" \
    "$data/applications/hikari-music.desktop"
fi
for png in "$assets"/icons/hicolor/*/apps/hikari-music.png; do
  size="$(basename "$(dirname "$(dirname "$png")")")"
  install -Dm644 "$png" "$data/icons/hicolor/$size/apps/hikari-music.png"
done
install -Dm644 "$assets/hikari-music.svg" "$data/icons/hicolor/scalable/apps/hikari-music.svg"
if command -v update-desktop-database >/dev/null; then
  update-desktop-database "$data/applications"
fi

install -Dm644 "$root/deploy/hikari-music-hub.service" "$config/systemd/user/hikari-music-hub.service"
systemctl --user daemon-reload

if (( https_handler )); then
  command -v gtk-launch >/dev/null || { echo "gtk-launch is required to forward web links" >&2; exit 1; }
  previous="$(xdg-mime query default x-scheme-handler/https)"
  if [[ "$previous" != hikari-music.desktop ]]; then
    [[ "$previous" =~ ^[a-zA-Z0-9][a-zA-Z0-9._-]*\.desktop$ ]] || {
      echo "Choose a default browser before registering Hikari Music for HTTPS" >&2
      exit 1
    }
    install -d -m 700 "$config/hikari-music"
    printf '%s\n' "$previous" > "$config/hikari-music/https-browser"
    xdg-mime default hikari-music.desktop x-scheme-handler/https
  fi
fi

echo "installed $HOME/.local/bin/hikari-music"
