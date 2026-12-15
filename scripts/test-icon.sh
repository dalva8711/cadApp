#!/usr/bin/env bash
# Checks that assets/icon/cadApp.icns holds every size from 16 to 1024 at @1x and @2x, with the right pixel dimensions.
# Usage: scripts/test-icon.sh
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
icns="$repo_root/assets/icon/cadApp.icns"
[[ -f "$icns" ]] || { echo "test-icon: FAIL: $icns missing (run scripts/build-icon.sh)" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
iconutil -c iconset "$icns" -o "$work/out.iconset"

fail=0
for base in 16 32 128 256 512; do
	for scale in 1 2; do
		if [[ $scale == 1 ]]; then name="icon_${base}x${base}.png"; else name="icon_${base}x${base}@2x.png"; fi
		want=$((base * scale))
		f="$work/out.iconset/$name"
		if [[ ! -f "$f" ]]; then
			echo "test-icon: FAIL: $name missing"; fail=1; continue
		fi
		w="$(sips -g pixelWidth "$f" | awk '/pixelWidth/{print $2}')"
		h="$(sips -g pixelHeight "$f" | awk '/pixelHeight/{print $2}')"
		if [[ "$w" != "$want" || "$h" != "$want" ]]; then
			echo "test-icon: FAIL: $name is ${w}x${h}, want ${want}x${want}"; fail=1
		else
			echo "test-icon: ok   $name ${w}x${h}"
		fi
	done
done
[[ $fail == 0 ]] || exit 1
echo "test-icon: PASS (16 to 1024 at @1x and @2x)"
