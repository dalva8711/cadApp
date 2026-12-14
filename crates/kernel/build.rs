//! Fails the build unless OCCT was fetched and sha256-verified by `scripts/fetch-occt.sh`
//! (ADR 0003, condition 1; review 1.21–1.22 S1).
//!
//! The repo's `.cargo/config.toml` points cadrum at the verified tree through `OCCT_ROOT`. Cargo
//! only loads that file when invoked from inside the repo, so `cargo --manifest-path ...` from
//! elsewhere would let cadrum download an unverified prebuilt. This script closes that gap:
//! without `OCCT_ROOT` and a stamp whose hash is pinned in `third_party/occt/SHA256SUMS`, the
//! build stops, so nothing unverified is ever linked into cadApp.
//!
//! Escape hatch for LGPL relinking against your own OCCT build (see BUILDING.md):
//! set `CADAPP_ALLOW_UNPINNED_OCCT=1`.

use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    println!("cargo::rerun-if-env-changed=OCCT_ROOT");
    println!("cargo::rerun-if-env-changed=CADAPP_ALLOW_UNPINNED_OCCT");

    if env::var_os("CADAPP_ALLOW_UNPINNED_OCCT").is_some_and(|v| v == "1") {
        println!("cargo::warning=CADAPP_ALLOW_UNPINNED_OCCT=1: skipping the OCCT sha256 pin check");
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let sums_path = manifest_dir.join("../../third_party/occt/SHA256SUMS");
    println!("cargo::rerun-if-changed={}", sums_path.display());

    if let Err(msg) = verify(&sums_path) {
        fail(&msg);
    }
}

fn verify(sums_path: &Path) -> Result<(), String> {
    let root = env::var_os("OCCT_ROOT").map(PathBuf::from).ok_or_else(|| {
        "OCCT_ROOT is not set. Build from inside the cadApp repo (so .cargo/config.toml applies) \
         after running scripts/fetch-occt.sh"
            .to_owned()
    })?;
    let stamp_path = root.join(".cadapp-verified-sha256");
    println!("cargo::rerun-if-changed={}", stamp_path.display());

    let stamp = fs::read_to_string(&stamp_path).map_err(|e| {
        format!(
            "no verified-OCCT stamp at {} ({e}); run scripts/fetch-occt.sh",
            stamp_path.display()
        )
    })?;
    let stamp = stamp.trim();

    let dir_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("OCCT_ROOT has no directory name: {}", root.display()))?;
    let tarball = format!("{dir_name}.tar.xz");

    let sums = fs::read_to_string(sums_path)
        .map_err(|e| format!("cannot read {} ({e})", sums_path.display()))?;
    let pinned = sums
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .find_map(|l| {
            let mut parts = l.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some(hash), Some(file)) if file == tarball => Some(hash.to_owned()),
                _ => None,
            }
        })
        .ok_or_else(|| format!("{tarball} has no pinned sha256 in {}", sums_path.display()))?;

    if stamp == pinned {
        Ok(())
    } else {
        Err(format!(
            "OCCT at {} was verified against sha256 {stamp}, but SHA256SUMS pins {pinned}; re-run scripts/fetch-occt.sh",
            root.display()
        ))
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("error: unverified OCCT: {msg}");
    println!("cargo::error=unverified OCCT: {msg}");
    std::process::exit(1);
}
