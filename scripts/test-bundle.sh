#!/usr/bin/env bash
# Checks target/release/cadApp.app as produced by scripts/bundle.sh (task 2.36):
# Info.plist keys and values, the icon, the executable, the ad-hoc signature, and that every
# non-system dylib the executable references is inside the bundle. Static checks only; it doesn't
# launch the app (SELFTEST from the bundle is a separate step, see BUILDING.md).
#
# Usage: scripts/test-bundle.sh [path/to/cadApp.app]
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
app="${1:-$repo_root/target/release/cadApp.app}"
plist="$app/Contents/Info.plist"

# The literal from ADR 0009. The bundle must match both this and the constant in the code.
adr_bundle_id="io.github.dalva8711.cad"

fail=0
ok() { echo "test-bundle: ok   $*"; }
bad() { echo "test-bundle: FAIL: $*"; fail=1; }

[[ -d "$app" ]] || { echo "test-bundle: FAIL: $app missing (run scripts/bundle.sh)" >&2; exit 1; }
[[ -f "$plist" ]] || { echo "test-bundle: FAIL: $plist missing" >&2; exit 1; }

if plutil -lint "$plist" >/dev/null; then ok "Info.plist lints"; else bad "Info.plist does not lint"; fi

key() { plutil -extract "$1" raw -o - "$plist" 2>/dev/null || true; }
expect_key() {
	local k="$1" want="$2" got
	got="$(key "$k")"
	if [[ "$got" == "$want" ]]; then ok "$k = $got"; else bad "$k is '$got', want '$want'"; fi
}

code_bundle_id="$(sed -n 's/^pub const BUNDLE_ID: &str = "\([^"]*\)";$/\1/p' "$repo_root/crates/app/src/identity.rs")"
[[ "$code_bundle_id" == "$adr_bundle_id" ]] ||
	bad "identity.rs BUNDLE_ID is '$code_bundle_id', ADR 0009 says '$adr_bundle_id'"

version="$(cd "$repo_root" && cargo metadata --no-deps --format-version 1 --offline 2>/dev/null |
	python3 -I -c 'import json, sys
pkgs = [p for p in json.load(sys.stdin)["packages"] if p["name"] == "cad-app"]
print(pkgs[0]["version"] if len(pkgs) == 1 else "")')"
[[ -n "$version" ]] || bad "could not read the cad-app version from cargo metadata"

exe="$(key CFBundleExecutable)"
bin="$app/Contents/MacOS/$exe"

expect_key CFBundleIdentifier "$adr_bundle_id"
expect_key CFBundleName "cadApp"
expect_key CFBundleDisplayName "cadApp"
expect_key CFBundleExecutable "cad-app"
expect_key CFBundlePackageType "APPL"
expect_key CFBundleShortVersionString "$version"
expect_key CFBundleVersion "$version"
expect_key CFBundleIconFile "cadApp"
expect_key CFBundleInfoDictionaryVersion "6.0"
expect_key NSHighResolutionCapable "true"
expect_key NSPrincipalClass "NSApplication"
expect_key LSApplicationCategoryType "public.app-category.graphics-design"

# The executable: present, runnable, arm64 Mach-O.
if [[ -n "$exe" && -f "$bin" && -x "$bin" ]]; then ok "executable $exe present and executable"; else bad "executable '$bin' missing or not executable"; fi
desc="$(file -b "$bin" 2>/dev/null || true)"
if [[ "$desc" == *"Mach-O 64-bit executable arm64"* ]]; then ok "file: $desc"; else bad "file says '$desc', want an arm64 Mach-O executable"; fi

# LSMinimumSystemVersion is present and equals the minimum the linker recorded in the binary.
minos="$(otool -l "$bin" 2>/dev/null | awk '/cmd LC_BUILD_VERSION/{f=1} f && $1=="minos"{print $2; exit}')"
if [[ -n "$minos" ]]; then expect_key LSMinimumSystemVersion "$minos"; else bad "no LC_BUILD_VERSION minos in $bin"; fi

# The icon (and that it's the committed one).
icon="$app/Contents/Resources/cadApp.icns"
if [[ -f "$icon" ]] && cmp -s "$icon" "$repo_root/assets/icon/cadApp.icns"; then ok "Resources/cadApp.icns matches assets/icon/cadApp.icns"; else bad "Resources/cadApp.icns missing or differs from assets/icon/cadApp.icns"; fi

for f in LICENSE-MIT LICENSE-APACHE THIRD_PARTY_NOTICES.md; do
	if [[ -f "$app/Contents/Resources/$f" ]]; then ok "Resources/$f present"; else bad "Resources/$f missing"; fi
done

# Signature (ad-hoc is fine; it must cover Info.plist and Resources).
if codesign --verify --deep --strict "$app" 2>/dev/null; then ok "codesign --verify --deep --strict"; else bad "codesign --verify failed"; fi
# Captured first: with pipefail, `grep -q` closing the pipe early would fail the pipeline.
sig_info="$(codesign -dv "$app" 2>&1 || true)"
if grep -qx "Identifier=$adr_bundle_id" <<<"$sig_info"; then ok "signature identifier is $adr_bundle_id"; else bad "signature identifier is not $adr_bundle_id"; fi

# Linked libraries: system ones are fine; anything else must resolve inside the bundle.
rpaths=()
while IFS= read -r p; do rpaths+=("$p"); done < <(otool -l "$bin" | awk '/cmd LC_RPATH/{f=1} f && $1=="path"{print $2; f=0}')
for p in "${rpaths[@]+"${rpaths[@]}"}"; do
	case "$p" in
	@executable_path/* | @loader_path/*) ok "LC_RPATH $p is bundle-relative" ;;
	*) bad "LC_RPATH $p points outside the bundle" ;;
	esac
done
macos_dir="$app/Contents/MacOS"
resolve_in_bundle() {
	local ref="$1" cand
	case "$ref" in
	@executable_path/* | @loader_path/*)
		cand="$macos_dir/${ref#*/}"
		[[ -f "$cand" ]] && return 0
		;;
	@rpath/*)
		for p in "${rpaths[@]+"${rpaths[@]}"}"; do
			cand="$macos_dir/${p#*/}/${ref#@rpath/}"
			[[ -f "$cand" ]] && return 0
		done
		;;
	esac
	return 1
}
deps=0
while IFS= read -r ref; do
	deps=$((deps + 1))
	case "$ref" in
	/usr/lib/* | /System/Library/*) ;;
	*)
		if resolve_in_bundle "$ref"; then ok "dylib $ref is inside the bundle"; else bad "dylib $ref is not a system library and not inside the bundle"; fi
		;;
	esac
done < <(otool -L "$bin" | tail -n +2 | awk '{print $1}')
if [[ $deps -gt 0 ]]; then ok "$deps linked libraries checked (system ones allowed)"; else bad "otool -L listed no libraries"; fi

[[ $fail == 0 ]] || exit 1
echo "test-bundle: PASS"
