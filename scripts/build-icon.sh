#!/usr/bin/env bash
# Builds assets/icon/cadApp.icns from the master SVG (macOS only: AppKit via swift, and iconutil).
# Each size is rasterized straight from the vector, not downscaled from 1024, so small sizes stay crisp.
# The generated .icns is committed, so scripts/bundle.sh (2.36) does not need to run this.
#
# Usage: scripts/build-icon.sh
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
icon_dir="$repo_root/assets/icon"
svg="$icon_dir/cadApp-icon.svg"
iconset="$icon_dir/cadApp.iconset"

rm -rf "$iconset"
mkdir -p "$iconset"

args=()
for base in 16 32 128 256 512; do
	args+=("$base" "$iconset/icon_${base}x${base}.png")
	args+=("$((base * 2))" "$iconset/icon_${base}x${base}@2x.png")
done
swift "$repo_root/scripts/rasterize-svg.swift" "$svg" "${args[@]}"

iconutil -c icns "$iconset" -o "$icon_dir/cadApp.icns"
echo "build-icon: wrote $icon_dir/cadApp.icns"
