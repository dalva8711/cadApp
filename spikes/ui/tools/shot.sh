#!/bin/sh
# Usage: shot.sh <pid> <out.png>
# Captures ONLY the given process's main window (no full-screen capture).
# Requires the Screen Recording permission of the host terminal (available here).
# Global synthetic input (CGEvent to HID tap) is NOT available (Accessibility is not granted),
# so spikes must verify input by injecting events in-process.
set -e
dir=$(cd "$(dirname "$0")" && pwd)
[ -x "$dir/winfind" ] || swiftc -O "$dir/winfind.swift" -o "$dir/winfind"
set -- "$1" "$2" $("$dir/winfind" "$1")
[ -n "$3" ] || { echo "no window for pid $1" >&2; exit 1; }
screencapture -x -o -l "$3" "$2"
echo "captured window $3 (${6}x${7} pt at $4,$5) -> $2"
