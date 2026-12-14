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

## Building against a different OCCT
*To be completed in the release phase.* In short: point `OCCT_ROOT` at an OCCT install laid out like the prebuilt tree:
```sh
CADAPP_ALLOW_UNPINNED_OCCT=1 cargo build --config 'env.OCCT_ROOT.value="/abs/path/to/occt"' --config 'env.OCCT_ROOT.relative=false'
```
or build OCCT from source with cadrum's `source` feature and a sha256-verified `CADRUM_SOURCE_URL` (ADR 0003, "Escape hatch").

## Build-time pin check
`crates/kernel/build.rs` stops the build unless `OCCT_ROOT` is set and its `.cadapp-verified-sha256` stamp matches the hash pinned in `third_party/occt/SHA256SUMS`. This also covers `cargo --manifest-path ...` run from outside the repo, where `.cargo/config.toml` isn't loaded (review 1.21–1.22, S1). To relink deliberately against your own OCCT build, set `CADAPP_ALLOW_UNPINNED_OCCT=1`, as shown above.
