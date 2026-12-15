# 0006: Project license

- **Status:** Accepted (2026-12-14, after the task 1.20 review: [`docs/specs/adr-review.md`](../specs/adr-review.md)). The CI `licenses` job is green on `main` (run 49335180780). Amended 2026-12-14 (task 2.5): icon and artwork licenses (Lucide ISC plus our own SVGs, the app icon), and rows for the crates that ADRs 0007, 0009 and 0010 place in new crates (`objc2-foundation`, `serde`/`serde_json` in `cad-app`, `image`/`png` as a `cad-ui` dev-dependency). No new crate enters `Cargo.lock`, and `deny.toml` is unchanged.
- **Date:** 2026-12-14
- **Phase:** 1 (task 1.19)
- **Depends on:** ADR 0002 (UI framework), 0003 (geometry kernel), 0004 (sketch solver), and 0005 (file format). Each lists its own dependencies' licenses. This ADR consolidates them and decides the project license.
- **Evidence:** the license sections of ADRs 0002–0005, `cargo info` and crates.io checks (2026-12-14), and `cargo deny check licenses` (cargo-deny 0.22.3) run with the new `deny.toml` against the workspace and against the spike crates that hold every chosen stack: `spikes/ui/gpui`, `spikes/kernel-bench/occt`, `spikes/solver/custom`, `spikes/solver/ezpz`, and `spikes/file-format`. **All pass.**

## Context
cadApp is free and open source. The workspace declares `license = "MIT OR Apache-2.0"`. The user decided to **keep `MIT OR Apache-2.0` unless a chosen dependency forces GPL** (GPL-3.0-or-later). Copyleft dependencies are acceptable as long as we record and meet their obligations (phase-1.md, answers 1 and 4).

This ADR asks two questions of every chosen dependency:
1. Does its license force the project license to change?
2. What must we do to distribute cadApp lawfully?

It also sets up the tooling that keeps the answer true: `deny.toml`, a CI license check, and the notices file.

## Options considered
1. **Keep `MIT OR Apache-2.0` (chosen).** This is possible only if no linked dependency is GPL or AGPL, or under any other license whose terms reach our own code. That's the case (below).
   - It's the Rust-ecosystem default. Contributors and downstream users know it, and it lets our crates be reused anywhere.
   - Apache-2.0 adds an explicit patent grant. MIT adds compatibility with GPL-2.0-only.
2. **GPL-3.0-or-later.** This would be required only if we linked a GPL dependency. Examples are Slint under its GPLv3 option, or SolveSpace's `libslvs`. Neither was chosen (ADR 0002, ADR 0004). Switching anyway would add no freedom for users that LGPL-2.1 §6 compliance doesn't already give. It would also stop permissive reuse of our crates.
3. **MPL-2.0 or LGPL for cadApp itself.** Nothing requires it, and it complicates reuse. Rejected.

## Dependency licenses and obligations
"Linked" means the code is in the shipped binary. Build-only and test-only dependencies create no obligation for the shipped app.

| Dependency (ADR) | Version | License | How it's used | Forces a license change? | What it obliges us to do |
|---|---|---|---|---|---|
| **OCCT**, through `cadrum` (0003) | 8.0.2, patched by cadrum 0.9.3 | **LGPL-2.1 with the Open CASCADE Exception 1.0**. `cadrum` itself is MIT. | **Statically** linked into `cad-app` | **No.** LGPL-2.1 covers OCCT, not the work that uses it. | See "OCCT obligations" below. `cargo deny` sees only cadrum's `MIT`, so this entry is maintained by hand. |
| `faer` (0004) | 0.24.4 | MIT (crate). Ships **BSD-3-Clause** notices (LAPACK, SuiteSparse AMD and COLAMD) and **MPL-2.0** (Eigen-derived SVD). | Linked (`cad-sketch`) | No. BSD is permissive, and MPL-2.0 is file-level. | Keep the MIT notice. Reproduce the 3 BSD-3-Clause copyright notices and disclaimers in `THIRD_PARTY_NOTICES.md`, and don't use the authors' names for endorsement. MPL-2.0: say where the covered files' source is (the unmodified crate on crates.io), and publish any changes to them under MPL-2.0. `cargo deny` sees only `MIT`, so this is maintained by hand. |
| `ezpz` (0004) | 0.2.29 | MIT | **Test-only** dev-dependency of `cad-sketch` | No | Nothing for the shipped app. If it's ever promoted to a runtime fallback, ship its MIT text: the crate archive has no LICENSE file, so it comes from the KittyCAD repository. Pin exactly (`=0.2.29`), because the crates.io name once belonged to an unrelated crate. |
| **GPUI stack** (0002): `gpui-pre*` 0.3.16; `gpui-component`, `gpui-base`, `gpui-component-macros`, `gpui-kit-assets` 0.13.0 | as listed | **Apache-2.0**. The bundled Lucide icons are **ISC**, and the Feather-derived ones are **MIT**. | Linked (`cad-app`; since ADR 0007 gpui-component, gpui-base and gpui-kit-assets through `cad-ui`) | No | Ship the Apache-2.0 text (our `LICENSE-APACHE` is the same text) and keep the notices. The crates have no `NOTICE` file. Mark any modified files if we fork. Keep the Lucide ISC and Feather MIT notices. |
| GPUI transitive: `option-ext` | 0.2.0 | **MPL-2.0** | Linked (through `dirs-sys`) | No | Same MPL-2.0 duty as above. We don't modify it. |
| GPUI transitive: `cbindgen`; `dwrote` | 0.28.0; 0.11.5 | MPL-2.0 | `cbindgen` runs in a build script only and isn't linked. `dwrote` is Windows only. | No | None today. `dwrote` gets the MPL-2.0 duty when Windows ships. |
| GPUI transitive: `enum-iterator` (+ `enum-iterator-derive`) | 2.3.0 (derive 1.5.0) | 0BSD | Linked | No | None. |
| `wgpu` 31 and its `wgpu-*` and `naga` crates (0002) | 31.0.1 | MIT OR Apache-2.0 | Linked (`cad-render`) | No | Keep the notices. |
| `accesskit`, `accesskit_macos`; `objc2*` (0002) | 0.25.2, 0.27.3; `objc2` 0.6.5 and 0.5.3, `objc2-*` 0.3.2 and 0.2.2, `objc2-encode` 4.1.0 | MIT OR Apache-2.0; MIT; Zlib OR Apache-2.0 OR MIT | Linked | No | Keep the notices. |
| `bytemuck` (+ `bytemuck_derive`), `libc` (0002, tasks 1.23–1.24) | 1.25.2 (derive 1.12.1), 0.2.191 | Zlib OR Apache-2.0 OR MIT; MIT OR Apache-2.0 | Linked (`cad-render`; `cad-app`) | No | Keep the notices. |
| `zip` (0005) | 9.9.0 | MIT | Linked (`cad-doc`) | No | Keep the notice. Default features are off. |
| `block2` (0002, task 2.11) | 0.6 | MIT | Linked. Was transitive; now also a direct `cad-app` dependency (macOS) for the Reduce Transparency observer block | No | Keep the notice. Not a new crate; `deny.toml` unchanged. |
| `futures` (0002, task 2.11) | 0.3 | MIT OR Apache-2.0 | Linked. Was transitive; now also a direct `cad-app` dependency (no default features, `std`) for the observer's wake-up channel | No | Keep the notice. Not a new crate; `deny.toml` unchanged. |
| `objc2-foundation` (0009, task 2.5) | 0.3.2 | MIT | Linked. Was transitive (through `gpui-base` and `objc2-app-kit`); now also a direct `cad-app` dependency for the settings path | No | Keep the notice. Not a new crate. |
| `serde`, `serde_json` in `cad-app` (0009, task 2.5) | 1.0.230, 1.0.157 | MIT OR Apache-2.0 | Linked (already in `Cargo.lock` through GPUI; `cad-doc` doesn't use them until Phase 7) | No | Keep the notices. Not a new crate; task 2.33 adds them to `[workspace.dependencies]`. |
| `image` (+ `png`) (0010, task 2.5) | 0.25.10 (`png` 0.18.1) | MIT OR Apache-2.0 | Already linked through `gpui-pre` (its `image` feature set). The new use is a **test-only** dev-dependency of `cad-ui` for golden PNGs | No | Keep the notices (already required by the GPUI link). Not a new crate. |
| `proptest` (0003) | 1.12.0 | MIT OR Apache-2.0 | **Test-only** dev-dependency of `cad-kernel` (task 1.22) | No | Nothing for the shipped app. |
| `serde`, `serde_derive`, `serde_json`, `flate2`, `thiserror` (0004, 0005) | 1.0.230, 1.0.157, 1.1.11, 2.0.21 | MIT OR Apache-2.0 | Linked | No | Keep the notices. |
| `zlib-rs`, `foldhash` (0003, 0005) | 0.6.9, 0.2.0 | Zlib | Linked | No | Don't misrepresent their origin. Listing them in the notices is enough. |
| `cxx`, `glam`, `hashbrown`, `indexmap`, and other transitive crates (0003–0005) | — | MIT, Apache-2.0, Unlicense, MIT-0, Unicode-3.0, BSD, ISC | Linked | No | Keep the notices. |
| cadrum's build-script dependencies: `minreq`, `rustls`, `webpki-roots` (CDLA-Permissive-2.0), `aws-lc-sys`, `cxx-build`, `cc`, `tar`, `lzma-rust2` | — | Permissive | Build only, **not linked** | No | None for the shipped app. |
| `libc++` (macOS system) | — | Apache-2.0 WITH LLVM-exception | Dynamically linked from the OS | No | None. |

### Icons and artwork (amended in task 2.5)
| Asset | Source | License | Obligation |
|---|---|---|---|
| General UI icons | **Lucide**, as shipped in `gpui-kit-assets` 0.13.0 (`LICENSE-LUCIDE`). Rendered at 16 pt; the stroke width may be tuned (for example to 1.5), which is a modification the license allows | **ISC**; the Feather-derived subset is **MIT** (Copyright (c) 2013-present Cole Bemis) | Keep the ISC and MIT copyright and permission notices in `THIRD_PARTY_NOTICES.md` (already listed; the full texts are pasted before release). No other duty, modified or not. |
| CAD glyphs (sketch, extrude, revolve, fillet, chamfer, and similar) and the app icon (the placeholder cube, then the final icon) | **Drawn by the project** as SVG (and the `.icns` built from them, task 2.35), stored in the repository | The project license, **MIT OR Apache-2.0** | None beyond our own license. A glyph may start from a Lucide shape; it then stays under ISC as well and keeps the Lucide notice. |

Rules:
- **No SF Symbols, and no icons copied from other apps or proprietary sets.** Apple's SF Symbols terms restrict them to software for Apple platforms and exclude app icons and logos, which conflicts with an open-source, later cross-platform app; GPUI also can't load them as SVG (phase-2-ui-input.md). Icons with unclear provenance (pasted from the web, generated by tools whose output terms are unknown) are not accepted.
- Every new icon file records its origin (Lucide name, or "original") in a comment or a sidecar list next to it, so the notices can be generated before release.
- Any other icon set needs this table amended first, and must carry a license in `deny.toml`'s allowed list (ISC and MIT already are).

**`deny.toml`:** checked for task 2.5 and **unchanged**. ISC, MIT and Apache-2.0 are already allowed, and no new crate enters `Cargo.lock` (the crates above were already present). The icon files are not crates, so `cargo deny` can't see them; they're tracked by hand in the table above, like OCCT and `faer`.

**Not chosen, and why they matter:**
- **Slint** (GPLv3, royalty-free, or commercial; ADR 0002) would have added an attribution duty, or GPLv3 for the binary.
- **SolveSpace `libslvs`** (GPLv3) and **planegcs** (LGPL), both from ADR 0004, were not adopted.
- **`opencascade-sys`** (LGPL-2.1; ADR 0003) was replaced by `cadrum`.

### OCCT obligations (LGPL-2.1 with the exception), restated from ADR 0003
OCCT is the only copyleft component whose obligations go beyond keeping notices. For every binary release we must:
1. **Allow relinking (LGPL-2.1 §6).** OCCT is statically linked, so users must be able to rebuild cadApp against a modified OCCT. **We meet this by publishing our complete source** at the release tag, with `Cargo.lock` pinning cadrum, plus `BUILDING.md` documenting how to build against a different OCCT (`OCCT_ROOT`, or cadrum's `source` feature with `CADRUM_SOURCE_URL`). Our license terms must not forbid modifying the app for the user's own use, or reverse engineering it to debug such modifications. MIT and Apache-2.0 don't, and we must not add an EULA that does.
2. **Provide the corresponding OCCT source (§6).** That's upstream `V8_0_2` **plus cadrum 0.9.3's `patches/` and stubs**. Each release's notes link to the exact upstream tag and the cadrum patches, and attach or mirror that source next to the binaries. The prebuilt tarball's `OCCT-8_0_2/` directory already holds the patched files.
3. **Notices.** The Open CASCADE exception requires a **prominent notice that cadApp uses Open CASCADE Technology**. It goes in the About window, the README, and `THIRD_PARTY_NOTICES.md`. Ship `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt` inside the app bundle.
4. **Distribution channel.** Direct download and Homebrew are fine. The **Mac App Store's** terms are widely considered incompatible with LGPL §6 and §10, so App Store distribution needs legal review first (see "Revisit if").

## Decision
**cadApp stays `MIT OR Apache-2.0`.** No chosen dependency forces GPL:
- The only copyleft licenses in the shipped binary are **LGPL-2.1** (OCCT, with the exception) and **MPL-2.0** (`option-ext`, plus Eigen-derived files in `faer`).
- Both are weak copyleft. Their obligations attach to *their* code, never to ours, and we meet them as described above.
- `Cargo.toml`'s `license = "MIT OR Apache-2.0"` is unchanged.

Contributions are accepted under the same dual license. This is Apache-2.0 §5's default for submissions, and will be stated in `CONTRIBUTING.md` when that file is written.

### What this task adds
- **`LICENSE-MIT`** (copyright "cadApp contributors") and **`LICENSE-APACHE`** (the canonical Apache License 2.0 text from apache.org) at the repository root.
- **`THIRD_PARTY_NOTICES.md`**: a stub listing every obligation above. Before the first release it's completed with the full per-crate notice text, generated from `Cargo.lock`, and bundled into the app and shown from the About window. The release phase chooses the generator tool and records it in an ADR if it adds a dependency.
- **`deny.toml`**, the policy for `cargo deny check licenses`:
  - **Allowed:**
    - the permissive set: MIT, MIT-0, Apache-2.0 (and WITH LLVM-exception), BSD-2/3-Clause, ISC, Zlib, 0BSD, BSL-1.0, CC0-1.0, Unlicense, Unicode-3.0
    - **MPL-2.0** (file-level, compatible with our license)
    - ~~LGPL-2.1-only / LGPL-2.1-or-later, for OCCT.~~ **Removed in task 1.21** ([`adr-review.md`](../specs/adr-review.md) S2): cadrum declares MIT, so cargo-deny never sees OCCT and these entries matched no crate; their only effect was to let a *new* LGPL crate pass silently. OCCT stays tracked by hand. An LGPL crate approved in a future ADR is added as a per-crate `[[licenses.exceptions]]` entry.
  - **One exception:** `webpki-roots`, under CDLA-Permissive-2.0. It's build-only.
  - **Settings:** our own unpublished crates are ignored, and the target platforms are listed (macOS on arm64 and x86_64, plus the planned Windows and Linux ports).
  - **GPL and AGPL are deliberately absent**, so adding one fails CI and forces this ADR to be revisited.
- **CI:** a `licenses` job in `.github/workflows/ci.yml` runs `EmbarkStudios/cargo-deny-action@v2` (latest release v2.1.5, checked with `gh api` on 2026-12-14) with `check licenses`. It runs on `ubuntu-latest`, because the action is a Docker container action, which macOS runners can't run. License metadata doesn't depend on the host platform.

**Result today:** `cargo deny check licenses` reports **`licenses ok`** on the workspace (which has no external dependencies yet). With the same `deny.toml`, it also reports `licenses ok` on all five spike crates that hold the chosen stacks.

## Consequences
**Easier:**
- Our crates stay reusable under the Rust-ecosystem default license.
- A dependency that would change the project license is caught by CI before it merges, not discovered at release time.

**Harder:**
- Every release must ship the OCCT source pointer and patches, the LGPL text and exception, and a complete notices file, and must keep the full source public.
- `cargo deny` can't see two obligations: OCCT inside `cadrum`, and the BSD and MPL notices inside `faer`. **They're maintained by hand**, in this ADR and in `THIRD_PARTY_NOTICES.md`. Any upgrade of `cadrum` or `faer` must re-check them.
- No EULA or distribution terms may restrict modification or reverse engineering for debugging (LGPL §6).

**Release checklist items this ADR creates** (for the release phase plan):
1. Generate the full notices from `Cargo.lock` and complete the "To do" items in `THIRD_PARTY_NOTICES.md`.
2. Bundle `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY_NOTICES.md`, `LICENSE_LGPL_21.txt`, and `OCCT_LGPL_EXCEPTION.txt` in the `.app`, and show them from About, with the Open CASCADE notice.
3. Link or attach the OCCT `V8_0_2` source plus the cadrum patches with each release.
4. Write `BUILDING.md`, including the instructions for relinking against a different OCCT.

### App icon artwork (task 2.35)
The placeholder app icon is **original work for this project**: a hand-authored SVG (`assets/icon/cadApp-icon.svg`, an isometric cube in the accent colors on a light macOS-style tile). No third-party artwork, trace or template is used (Apple's icon grid is followed only as a layout guideline). It is under the same license as the rest of the repository. `assets/icon/cadApp.icns` is generated from it by `scripts/build-icon.sh` and committed, so bundling needs no rasterizer. It is a placeholder until the name and icon are settled near release.

### Revisit if
- A dependency licensed GPL (any version) or AGPL becomes necessary. CI will fail first. The choice is then to drop it, or to move to GPL-3.0-or-later. The second option needs user approval.
- We want to distribute through the **Mac App Store**, which needs a legal review of LGPL-2.1 §6 and §10 against Apple's terms.
- OCCT or cadrum changes its license or linking model, or `faer` adds code under another license.
- A new LGPL dependency is proposed. It needs its own obligations entry here and a per-crate exception in `deny.toml` (CI fails without one).
