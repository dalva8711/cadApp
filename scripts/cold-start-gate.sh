#!/usr/bin/env bash
# Cold-start gate (ADR 0010 §5): launches the bundled app a few times and fails if the median
# FIRST_PRESENT_MS (process start to shell and viewport both on screen) is not under the limit.
# One launch before them is not counted: macOS scans a new bundle on its first launch.
#
# Usage: scripts/cold-start-gate.sh [limit_ms=1000] [runs=3]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
limit="${1:-1000}"
runs="${2:-3}"
bin="target/release/cadApp.app/Contents/MacOS/cad-app"
[[ -x "$bin" ]] || { echo "cold-start: FAIL: $bin missing (run scripts/bundle.sh)"; exit 1; }
config="$(mktemp -d)"
trap 'rm -rf "$config"' EXIT

launch() {
	local out
	out="$(CADAPP_CONFIG_DIR="$config" RUN_SECS=2 "$bin" 2>/dev/null)" || return 1
	sed -n 's/^FIRST_PRESENT_MS=//p' <<<"$out" | head -1
}

first="$(launch || true)"
echo "cold-start: first launch (not counted): ${first:-no frame} ms"
values=()
for ((i = 1; i <= runs; i++)); do
	ms="$(launch || true)"
	if [[ -z "$ms" ]]; then
		echo "cold-start: FAIL: run $i presented no frame"
		exit 1
	fi
	echo "cold-start: run $i: $ms ms"
	values+=("$ms")
done
median="$(printf '%s\n' "${values[@]}" | sort -g | awk '{v[NR]=$1} END{print v[int((NR+1)/2)]}')"
if awk -v m="$median" -v l="$limit" 'BEGIN{exit !(m < l)}'; then
	echo "cold-start: ok   median $median ms < $limit ms"
else
	echo "cold-start: FAIL: median $median ms, limit $limit ms"
	exit 1
fi
