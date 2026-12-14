#!/usr/bin/env bash
# Self-test for scripts/fetch-occt.sh (ADR 0003, condition 1). Offline: it serves the tarball that
# fetch-occt.sh already cached, through file:// URLs, to a copy of the script in a temp tree.
#
# Usage: scripts/fetch-occt.sh && scripts/test-fetch-occt.sh
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="$(rustc -vV | awk '/^host: /{print $2}')"
release_name="occt-8_0_2_rev0-${target//-/_}"
tarball="$release_name.tar.xz"
real="$repo_root/third_party/occt/downloads/$tarball"
[[ -f "$real" ]] || {
	echo "test-fetch-occt: run scripts/fetch-occt.sh first (no cached $tarball)" >&2
	exit 1
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
src="$work/served"
mkdir -p "$src"
cp "$real" "$src/$tarball"
export OCCT_FETCH_URL="file://$src/$tarball" OCCT_MIRROR_URL="file://$src/$tarball"

fails=0
check() {
	if eval "$2"; then echo "ok   - $1"; else echo "FAIL - $1"; fails=$((fails + 1)); fi
}

# A fresh tree holding a copy of the script and the given SHA256SUMS.
tree() {
	local t="$work/$1"
	mkdir -p "$t/scripts" "$t/third_party/occt"
	cp "$repo_root/scripts/fetch-occt.sh" "$t/scripts/"
	echo "$t"
}

# 1. Wrong pinned hash: non-zero exit, downloaded file deleted, nothing extracted.
t="$(tree wrong)"
echo "0000000000000000000000000000000000000000000000000000000000000000  $tarball" >"$t/third_party/occt/SHA256SUMS"
if "$t/scripts/fetch-occt.sh" "$target" >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "wrong hash exits non-zero" '[[ $rc -ne 0 ]]'
check "wrong hash deletes the download" '[[ ! -e "$t/third_party/occt/downloads/$tarball" ]]'
check "wrong hash extracts nothing" '[[ ! -e "$t/third_party/occt/$release_name" ]]'

# 2. Correct hash: extracts, and a second run is a no-op cache hit.
t="$(tree good)"
cp "$repo_root/third_party/occt/SHA256SUMS" "$t/third_party/occt/SHA256SUMS"
check "correct hash succeeds" '"$t/scripts/fetch-occt.sh" "$target" >/dev/null 2>&1'
check "correct hash extracts the tree" '[[ -f "$t/third_party/occt/$release_name/$release_name" ]]'
check "second run is a cache hit" '"$t/scripts/fetch-occt.sh" "$target" 2>/dev/null | grep -q "already present"'

# 3. Corrupted cached tarball: re-verified, deleted, and fetched again.
rm -rf "${t:?}/third_party/occt/$release_name"
printf 'tampered' >>"$t/third_party/occt/downloads/$tarball"
check "corrupted cache is replaced" '"$t/scripts/fetch-occt.sh" "$target" >/dev/null 2>&1'
check "replaced cache verifies" '(cd "$t/third_party/occt/downloads" && grep " $tarball\$" ../SHA256SUMS | shasum -a 256 -c - >/dev/null)'

# 4. Upstream unreachable, no mirror configured: clean non-zero exit, no partial file left behind.
t="$(tree nomirror)"
cp "$repo_root/third_party/occt/SHA256SUMS" "$t/third_party/occt/SHA256SUMS"
if OCCT_FETCH_URL="file://$work/missing/$tarball" OCCT_MIRROR_URL="" "$t/scripts/fetch-occt.sh" "$target" >"$work/nomirror.log" 2>&1; then rc=0; else rc=$?; fi
check "no mirror exits non-zero" '[[ $rc -ne 0 ]]'
check "no mirror explains itself" 'grep -q "no mirror is configured" "$work/nomirror.log"'
check "no mirror leaves no download" '[[ -z "$(ls -A "$t/third_party/occt/downloads" 2>/dev/null)" ]]'

# 5. Upstream unreachable, mirror configured: falls back and verifies.
t="$(tree mirror)"
cp "$repo_root/third_party/occt/SHA256SUMS" "$t/third_party/occt/SHA256SUMS"
check "mirror fallback succeeds" 'OCCT_FETCH_URL="file://$work/missing/$tarball" "$t/scripts/fetch-occt.sh" "$target" >/dev/null 2>&1'
check "mirror fallback extracts the tree" '[[ -f "$t/third_party/occt/$release_name/$release_name" ]]'

# 6. Unsupported target: refused.
check "unpinned target is refused" '! "$t/scripts/fetch-occt.sh" riscv64gc-unknown-none-elf >/dev/null 2>&1'

[[ $fails -eq 0 ]] && echo "test-fetch-occt: all passed" || {
	echo "test-fetch-occt: $fails failed" >&2
	exit 1
}
