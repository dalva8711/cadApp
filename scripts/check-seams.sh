#!/usr/bin/env bash
# Dependency rules that only `cargo tree` can check (task 2.38). Fast: resolves, never builds.
# - cadrum (OCCT) is a direct dependency of cad-kernel only (ADR 0003 §3)
# - gpui-component is a direct dependency of cad-ui only (ADR 0007)
# - GPUI's `test-support` feature is not in the release build of cad-app (ADR 0010 §5)
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
fail=0

only_dependent() { # crate, the one allowed dependent, why
	local got
	got="$(cargo tree --locked -i "$1" --depth 1 --prefix none -e normal,build,dev --target all |
		tail -n +2 | awk 'NF{print $1}' | sort -u | paste -sd' ' -)"
	if [[ "$got" == "$2" ]]; then
		echo "seams: ok   $1 is used by $2 only"
	else
		echo "seams: FAIL: $1 is used by '$got', want only $2 ($3)"
		fail=1
	fi
}

only_dependent cadrum cad-kernel "ADR 0003 §3"
only_dependent gpui-component cad-ui "ADR 0007"

# Into a variable first: a failing `cargo tree` must fail the script, not look like "no match".
features="$(cargo tree --locked -e features,normal -p cad-app --target aarch64-apple-darwin)"
if grep -q 'feature "test-support"' <<<"$features"; then
	echo "seams: FAIL: test-support is in the release feature tree of cad-app (ADR 0010)"
	fail=1
else
	echo "seams: ok   no test-support in the release build"
fi
exit "$fail"
