#!/usr/bin/env bash
# Fetch, verify and extract the prebuilt static OCCT that `cadrum` links (ADR 0003, condition 1).
#
# Usage: scripts/fetch-occt.sh [<rust-target-triple>]   (default: the host triple from `rustc -vV`)
#
# - Downloads `occt-8_0_2_rev0-<target>.tar.xz` from cadrum's GitHub release. If that fails and
#   `OCCT_MIRROR_URL` is set, it tries that mirror. cadApp's own mirror release is deferred until
#   the user approves publishing third-party binaries (ADR 0003, follow-ups), so by default there is
#   no mirror and an upstream failure is a clean, explained error.
# - Verifies it with `shasum -a 256 -c` against `third_party/occt/SHA256SUMS` (the single source of
#   truth). On a mismatch the file is deleted and the script exits non-zero.
# - Extracts it to `third_party/occt/<release-name>/`, which `.cargo/config.toml` points `OCCT_ROOT`
#   at, so cadrum's build script never touches the network.
# - Skips everything when that tree is already present for the pinned hash. A cached tarball is
#   always re-verified before it is extracted.
#
# Environment overrides (the hash check applies whatever the URL):
#   OCCT_FETCH_URL   primary download URL (default: cadrum's release asset)
#   OCCT_MIRROR_URL  fallback download URL (default: none; no cadApp mirror is published yet)
set -euo pipefail

# Keep in step with cadrum's build.rs (`OCCT_VERSION`, `BUILD_REVISION`) and `Cargo.toml`.
OCCT_TAG="occt-8_0_2_rev0"

die() {
	echo "fetch-occt: error: $*" >&2
	exit 1
}

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/.." && pwd)"
occt_dir="$repo_root/third_party/occt"
sums_file="$occt_dir/SHA256SUMS"
cache_dir="$occt_dir/downloads"

target="${1:-}"
if [[ -z "$target" ]]; then
	command -v rustc >/dev/null || die "rustc not found; pass the target triple explicitly"
	target="$(rustc -vV | awk '/^host: /{print $2}')"
fi
[[ "$target" =~ ^[A-Za-z0-9_.-]+$ ]] || die "invalid target triple '$target'"

# cadrum's release_name(): dashes in the triple become underscores.
release_name="${OCCT_TAG}-${target//-/_}"
tarball="${release_name}.tar.xz"
dest="$occt_dir/$release_name"
stamp="$dest/.cadapp-verified-sha256"

[[ -f "$sums_file" ]] || die "missing $sums_file"
sum_line="$(awk -v f="$tarball" '$1 !~ /^#/ && $2 == f { print; exit }' "$sums_file")"
[[ -n "$sum_line" ]] || die "no pinned sha256 for $tarball in third_party/occt/SHA256SUMS (target '$target' is not supported yet)"
pinned="${sum_line%% *}"
[[ "$pinned" =~ ^[0-9a-f]{64}$ ]] || die "malformed SHA256SUMS line for $tarball"

# Already extracted for this exact hash, and cadrum's marker file is present: nothing to do.
if [[ -f "$stamp" && "$(cat "$stamp")" == "$pinned" && -f "$dest/$release_name" ]]; then
	echo "fetch-occt: $release_name already present (sha256 $pinned)"
	exit 0
fi

verify() {
	# Runs `shasum -c` in the cache dir so the file name in the sums line resolves.
	(cd "$cache_dir" && printf '%s\n' "$sum_line" | shasum -a 256 -c -) >&2
}

download() {
	local url="$1" out="$2"
	echo "fetch-occt: downloading $url" >&2
	curl --fail --location --silent --show-error --retry 3 --proto '=https,file' --output "$out" "$url"
}

mkdir -p "$cache_dir"
cached="$cache_dir/$tarball"

if [[ -f "$cached" ]] && ! verify; then
	echo "fetch-occt: cached $tarball failed verification; deleting it" >&2
	rm -f "$cached"
fi

if [[ ! -f "$cached" ]]; then
	primary="${OCCT_FETCH_URL:-https://github.com/lzpel/cadrum/releases/download/$OCCT_TAG/$tarball}"
	mirror="${OCCT_MIRROR_URL:-}"
	partial="$cached.part"
	rm -f "$partial"
	if ! download "$primary" "$partial"; then
		rm -f "$partial"
		[[ -n "$mirror" ]] || die "download failed from $primary, and no mirror is configured (cadApp's mirror is deferred pending approval; set OCCT_MIRROR_URL to a copy of the same tarball, it is still sha256-checked)"
		echo "fetch-occt: primary download failed; trying the mirror" >&2
		download "$mirror" "$partial" || {
			rm -f "$partial"
			die "download failed from both $primary and $mirror"
		}
	fi
	mv "$partial" "$cached"
	if ! verify; then
		rm -f "$cached"
		die "sha256 mismatch for $tarball (expected $pinned); the file was deleted"
	fi
fi

# Extract into a scratch dir next to the destination, then move into place atomically.
tmp="$(mktemp -d "$occt_dir/.extract.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
tar -xJf "$cached" -C "$tmp"
[[ -d "$tmp/$release_name" ]] || die "$tarball has no top-level directory $release_name"
[[ -f "$tmp/$release_name/$release_name" ]] || die "$tarball lacks cadrum's marker file $release_name"
printf '%s\n' "$pinned" >"$tmp/$release_name/.cadapp-verified-sha256"
rm -rf "$dest"
mv "$tmp/$release_name" "$dest"
echo "fetch-occt: extracted $tarball to third_party/occt/$release_name (sha256 $pinned)"
