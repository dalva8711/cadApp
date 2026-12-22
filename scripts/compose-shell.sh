#!/usr/bin/env bash
# Composites the offscreen viewport render into the 1440x900 shell goldens, for look reviews
# (task 2.39): the goldens can't show the native viewport. Usage: scripts/compose-shell.sh <out folder>
set -euo pipefail
out="$(mkdir -p "${1:?usage: compose-shell.sh <out folder>}" && cd "$1" && pwd)"
cd "$(dirname "${BASH_SOURCE[0]}")/.."
raw="$(mktemp -d)"
trap 'rm -rf "$raw"' EXIT
DUMP_VIEWPORT="$raw" cargo test -q -p cad-render --test offscreen -- --ignored dump_the_viewport >/dev/null
for theme in light dark; do
	for state in typical empty error; do
		swift scripts/compose-shell.swift "docs/specs/screenshots/golden/shell/$state-1440x900-$theme.png" \
			"$raw/$theme.rgba" "$out/shell-$state-$theme.png"
	done
done
echo "compose-shell: wrote $out"
