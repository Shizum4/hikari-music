#!/bin/bash
set -e

pushd "$(dirname "$(readlink -f "$0")")" > /dev/null
trap 'popd > /dev/null 2>&1' EXIT

echo "Current directory inside script: $(pwd)"

if ! command -v flatpak-cargo-generator >/dev/null 2>&1; then
    echo "=========================================================================="
    echo " ERROR: 'flatpak-cargo-generator' is not installed or not in PATH."
    echo ""
    echo " To install it, run:"
    echo "   pipx install flatpak-cargo-generator"
    echo ""
    echo " Ensure pipx binaries are available in your PATH:"
    echo "   export PATH=\"\$PATH:\$HOME/.local/bin\""
    echo "=========================================================================="
    exit 1
fi

echo "==> Generating cargo-sources.json..."
flatpak-cargo-generator -o cargo-sources.json ../Cargo.lock

echo "==> Preparation complete!"
