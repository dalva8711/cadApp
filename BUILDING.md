# Building cadApp

> **Status: stub (Phase 1, task 1.21).** The section on relinking against a modified OCCT (LGPL-2.1 §6) is completed in the release phase. See [ADR 0003](docs/decisions/0003-geometry-kernel.md) and [ADR 0006](docs/decisions/0006-project-license.md).

## Requirements
- **macOS on Apple silicon** (`aarch64-apple-darwin`). It's the only target pinned in Phase 1.
- **Rust** (stable), through rustup or Homebrew.
- **Xcode command-line tools** (`xcode-select --install`), for the C++ compiler that builds cadrum's OCCT bridge.
- **No Metal Toolchain.** GPUI is built with `runtime_shaders`, so it compiles its shaders at startup instead of with Xcode's separately downloaded Metal Toolchain (ADR 0002).

## One-time setup: fetch the verified OCCT
```sh
scripts/fetch-occt.sh
```
This downloads cadrum's prebuilt static OCCT 8.0.2, checks it against the sha256 committed in `third_party/occt/SHA256SUMS`, and extracts it to `third_party/occt/<release-name>/` (gitignored). On a hash mismatch it deletes the file and fails. Re-running it is a no-op once the tree is in place.

`.cargo/config.toml` points cadrum at that tree (`OCCT_ROOT`) and replaces its download URL with a path that never exists, so **cadrum's build script never downloads anything**. If you skip this step, the build fails with an error naming `run-scripts-fetch-occt.sh-first`. `scripts/test-fetch-occt.sh` is the fetch script's offline self-test.

## Build, test, run
```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p cad-app
```

## App bundle
```sh
scripts/bundle.sh        # cargo build --release -p cad-app, then target/release/cadApp.app
scripts/test-bundle.sh   # checks the bundle; exits non-zero on any failure
SELFTEST=1 target/release/cadApp.app/Contents/MacOS/cad-app   # SELFTEST from the bundle
```
`scripts/bundle.sh` is plain shell (task 2.36). It copies the release binary to `Contents/MacOS/cad-app`, the committed icon to `Contents/Resources/cadApp.icns`, and `LICENSE-MIT`, `LICENSE-APACHE` and `THIRD_PARTY_NOTICES.md` to `Contents/Resources/`, writes `Info.plist`, and signs the bundle ad hoc (`codesign -s -`; no Developer ID and no notarization until Phase 10).

- **`Info.plist`:** `CFBundleIdentifier` comes from `BUNDLE_ID` in `crates/app/src/identity.rs` (`io.github.dalva8711.cad`, ADR 0009), the version from `cargo metadata` (the workspace version), and `LSMinimumSystemVersion` from the `minos` the linker recorded in the binary (`otool -l`, `LC_BUILD_VERSION`; Rust's default for `aarch64-apple-darwin`), so Launch Services and dyld agree. The other keys are fixed: name and display name "cadApp", `CFBundleIconFile` `cadApp`, `NSHighResolutionCapable`, `NSPrincipalClass` `NSApplication`, category `public.app-category.graphics-design`.
- **No `Frameworks` folder:** OCCT is linked statically (ADR 0003), and GPUI's icons and shaders are embedded in the binary, so the executable links only system libraries and frameworks. `scripts/test-bundle.sh` fails if that ever changes (a non-system dylib that isn't inside the bundle, or an `LC_RPATH` pointing outside it).
- **Arguments** after `scripts/bundle.sh` go to `cargo build`, for example the `OCCT_ROOT` override below when building from a git worktree that has no `third_party/occt/` tree. `BUNDLE_SKIP_BUILD=1` bundles the existing `target/release/cad-app` without building.
- **SELFTEST** needs an unlocked GUI session (it drives the real window with synthetic events); with the screen locked it fails fast. `RUN_SECS=2 target/release/cadApp.app/Contents/MacOS/cad-app` is a quick launch check that quits on its own.

## Building against a different OCCT
*To be completed in the release phase.* In short: point `OCCT_ROOT` at an OCCT install laid out like the prebuilt tree:
```sh
CADAPP_ALLOW_UNPINNED_OCCT=1 cargo build --config 'env.OCCT_ROOT.value="/abs/path/to/occt"' --config 'env.OCCT_ROOT.relative=false'
```
or build OCCT from source with cadrum's `source` feature and a sha256-verified `CADRUM_SOURCE_URL` (ADR 0003, "Escape hatch").

## Build-time pin check
`crates/kernel/build.rs` stops the build unless `OCCT_ROOT` is set and its `.cadapp-verified-sha256` stamp matches the hash pinned in `third_party/occt/SHA256SUMS`. This also covers `cargo --manifest-path ...` run from outside the repo, where `.cargo/config.toml` isn't loaded (review 1.21–1.22, S1). To relink deliberately against your own OCCT build, set `CADAPP_ALLOW_UNPINNED_OCCT=1`, as shown above.

## CI
The `check` job (`.github/workflows/ci.yml`, `macos-latest`) restores the verified OCCT tree from `actions/cache` (keyed on `third_party/occt/SHA256SUMS`), runs `scripts/fetch-occt.sh` and `scripts/test-fetch-occt.sh`, then fmt, clippy `-D warnings` and tests. It fails if cadrum ever logs an OCCT download, or if anything other than `cad-kernel` depends on cadrum. GPU tests skip themselves when no adapter is found; the job logs the runner's Metal device.

Measured in task 1.25 (`check` job run time, excluding time queued for a macOS runner):
- **OCCT not cached** (run 49346705789; target dir only partly restored): 9 min 3 s (fetch 3 s, self-test 12 s, clippy 3 min 2 s, test 4 min 17 s).
- **Cached** (OCCT tree and target dir restored; runs 49350933627 and 49351896594): 2 min 9 s and 2 min 32 s. Those runs took 12 min 14 s and 7 min 37 s end to end, most of it waiting for a macOS arm64 runner.

If a macOS job is cancelled because it was "not acquired by Runner", that is runner capacity, not a red build: `gh run rerun <run-id> --failed`.

**GPU in CI:** GitHub's macOS runners expose a Metal adapter ("Apple Paravirtual device"), so `cad-render`'s offscreen GPU tests actually run in CI instead of skipping. Confirmed in run 49359100555.
