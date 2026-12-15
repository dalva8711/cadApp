#!/usr/bin/env bash
# Builds the release binary and wraps it in target/release/cadApp.app (task 2.36).
# Plain shell and macOS tools only (plutil, codesign, otool, python3 -I); no bundler crate.
#
# - Bundle ID: read from crates/app/src/identity.rs (`BUNDLE_ID`, ADR 0009), so the code and the
#   Info.plist share one source. scripts/test-bundle.sh checks it against the ADR's literal too.
# - Version: the cad-app package version from `cargo metadata` (the workspace version).
# - LSMinimumSystemVersion: the `minos` the linker wrote into the binary (LC_BUILD_VERSION), so
#   Launch Services refuses exactly the systems dyld would refuse.
# - Icon: assets/icon/cadApp.icns (committed; scripts/build-icon.sh regenerates it).
# - Signing: ad-hoc (`codesign -s -`), enough to launch on Apple silicon on this machine.
#   No Developer ID and no notarization (Phase 10).
# - OCCT is statically linked (ADR 0003, ADR 0006) and GPUI's icons and shaders are embedded in
#   the binary, so the bundle has no Frameworks folder. scripts/test-bundle.sh fails if the binary
#   ever references a dylib outside the bundle that isn't a system library.
#
# Usage: scripts/bundle.sh [extra cargo build args...]
#   BUNDLE_SKIP_BUILD=1 scripts/bundle.sh   # bundle the existing target/release/cad-app
# Extra args go to `cargo build`, for example the OCCT_ROOT override from BUILDING.md when building
# from a git worktree:
#   scripts/bundle.sh --config 'env.OCCT_ROOT.value="/abs/path/to/occt"' --config 'env.OCCT_ROOT.relative=false'
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

die() { echo "bundle: FAIL: $*" >&2; exit 1; }

exe_name="cad-app"
app_name="cadApp"
release_dir="$repo_root/target/release"
app="$release_dir/$app_name.app"
icns="$repo_root/assets/icon/cadApp.icns"

[[ "$(uname -s)" == "Darwin" ]] || die "macOS only"
[[ -f "$icns" ]] || die "$icns missing (run scripts/build-icon.sh)"

# 1. Build.
if [[ "${BUNDLE_SKIP_BUILD:-}" != "1" ]]; then
	cargo build --release -p cad-app "$@"
fi
bin="$release_dir/$exe_name"
[[ -x "$bin" ]] || die "$bin missing (cargo build --release -p cad-app)"

# 2. Identity and version.
bundle_id="$(sed -n 's/^pub const BUNDLE_ID: &str = "\([^"]*\)";$/\1/p' crates/app/src/identity.rs)"
[[ "$bundle_id" =~ ^[A-Za-z0-9.-]+$ ]] || die "could not read BUNDLE_ID from crates/app/src/identity.rs"

version="$(cargo metadata --no-deps --format-version 1 --offline 2>/dev/null |
	python3 -I -c 'import json, sys
pkgs = [p for p in json.load(sys.stdin)["packages"] if p["name"] == "cad-app"]
print(pkgs[0]["version"] if len(pkgs) == 1 else "")')"
# CFBundleShortVersionString and CFBundleVersion accept only up to three dot-separated integers.
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "cad-app version '$version' is not MAJOR.MINOR.PATCH"

min_macos="$(otool -l "$bin" | awk '/cmd LC_BUILD_VERSION/{f=1} f && $1=="minos"{print $2; exit}')"
[[ "$min_macos" =~ ^[0-9]+(\.[0-9]+){1,2}$ ]] || die "could not read minos from $bin (otool -l)"

# 3. Lay out the bundle (always from scratch, so nothing stale survives).
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/$exe_name"
cp "$icns" "$app/Contents/Resources/cadApp.icns"
# License texts travel with the binary (ADR 0006). The release phase adds the LGPL text and the
# OCCT exception once they're in the repository.
for f in LICENSE-MIT LICENSE-APACHE THIRD_PARTY_NOTICES.md; do
	[[ -f "$f" ]] || die "$f missing"
	cp "$f" "$app/Contents/Resources/$f"
done
printf 'APPL????' >"$app/Contents/PkgInfo"

cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>$app_name</string>
	<key>CFBundleExecutable</key>
	<string>$exe_name</string>
	<key>CFBundleIconFile</key>
	<string>cadApp</string>
	<key>CFBundleIdentifier</key>
	<string>$bundle_id</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>$app_name</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$version</string>
	<key>CFBundleVersion</key>
	<string>$version</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.graphics-design</string>
	<key>LSMinimumSystemVersion</key>
	<string>$min_macos</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
	<key>NSSupportsAutomaticGraphicsSwitching</key>
	<true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null || die "Info.plist does not lint"

# 4. Ad-hoc sign the whole bundle (seals Info.plist and Resources) and verify.
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app" || die "codesign --verify failed"

echo "bundle: wrote $app ($bundle_id $version, macOS $min_macos+)"
echo "bundle: run SELFTEST with: SELFTEST=1 $app/Contents/MacOS/$exe_name"
