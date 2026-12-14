# Third-party notices

cadApp is licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. It includes or links third-party software under the licenses listed below.

> **Status: stub (Phase 1, task 1.19).** This file lists the obligations known from ADRs 0002–0006. The full per-crate notice text (every copyright line and license text of every linked crate) is generated from `Cargo.lock` before the first release, and this file is bundled in the app and shown from the About window. See [ADR 0006](docs/decisions/0006-project-license.md).

## Open CASCADE Technology (OCCT): geometry kernel
- **Version:** 8.0.2, as patched by `cadrum` 0.9.3 (3 patches to sweep and pipe-shell, 26 stubbed files, `OCC_CONVERT_SIGNALS` off). Statically linked.
- **License:** GNU Lesser General Public License v2.1, with the **Open CASCADE Exception 1.0**.
- **Notice:** cadApp uses Open CASCADE Technology (https://dev.opencascade.org).
- **Source:** the corresponding OCCT source is upstream tag `V8_0_2` plus `cadrum` 0.9.3's `patches/` and stubs. Each cadApp release links to it, and attaches or mirrors it, next to the binaries.
- **Relinking:** cadApp's complete source is public, so you can rebuild cadApp against a modified OCCT. See `BUILDING.md` (`OCCT_ROOT`, or cadrum's `source` feature). Nothing in cadApp's license forbids modifying the app for your own use, or reverse engineering it to debug such modifications.
- **Files to ship in the app bundle:** `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt`, from the OCCT distribution.

## faer: linear algebra (sketch solver)
- **Version:** 0.24.4. **Crate license:** MIT.
- **Included code under other licenses:**
  - `COPYING.LAPACK.BSD`: BSD-3-Clause (LAPACK)
  - `COPYING.SUITE_SPARSE.AMD.BSD` and `COPYING.SUITE_SPARSE.COLAMD.BSD`: BSD-3-Clause (SuiteSparse AMD and COLAMD orderings)
  - `COPYING.EIGEN.MPL2`: **MPL-2.0** (Eigen-derived divide-and-conquer SVD). The source of these files is the unmodified `faer` 0.24.4 crate on crates.io.
- *To do before release:* reproduce the three BSD copyright notices and disclaimers here, verbatim.

## GPUI and gpui-component: UI framework
- `gpui-pre*` 0.3.16 (Zed Industries) and `gpui-component`, `gpui-base`, `gpui-component-macros`, `gpui-kit-assets` 0.13.0 (Longbridge). **License:** Apache-2.0. The license text is in [LICENSE-APACHE](LICENSE-APACHE).
- **Lucide icons** (bundled through `gpui-kit-assets`): ISC License, Copyright (c) 2026 Lucide Icons and Contributors. The icons derived from Feather are under the MIT License, Copyright (c) 2013-present Cole Bemis.
- *To do before release:* paste the ISC and MIT texts from `gpui-kit-assets`' `LICENSE-LUCIDE`.

## MPL-2.0 components (file-level copyleft)
- `option-ext` 0.2.0 (linked, through `dirs-sys`), unmodified. Source: https://crates.io/crates/option-ext.
- The Eigen-derived files in `faer` (see above).
- MPL-2.0 covers only these files. If we change any of them, we publish the changed files under MPL-2.0.

## Permissively licensed crates
These crates are under MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, BSL-1.0, CC0-1.0, Unlicense, Unicode-3.0, or combinations of them. They include, among others:
- `wgpu` 31.0.1 and its `wgpu-*` and `naga` crates
- `accesskit`, `accesskit_macos`
- `objc2*` (0.6 and 0.5 lines, with `objc2-*` 0.3 and 0.2 and `objc2-encode`)
- `bytemuck`, `bytemuck_derive`, `libc`
- `cadrum` 0.9.3 (MIT), `cxx`, `glam`
- `foldhash` (Zlib)
- `serde`, `serde_json`
- `zip` (MIT), `flate2`
- `zlib-rs` (Zlib)
- `thiserror`

The obligation for each is to keep its copyright and license notice, which this file collects. **To do before release:** generate the complete list with each crate's notice text from `Cargo.lock`.

## Not shipped (listed for completeness)
- `ezpz` 0.2.29 (MIT): a test-only dev-dependency of `cad-sketch`, not linked into the app.
- `proptest` 1.12.0 (MIT OR Apache-2.0): a test-only dev-dependency of `cad-kernel`, not linked into the app.
- Build-time-only tools, not linked:
  - `cbindgen` (MPL-2.0), in GPUI's build script
  - `minreq`, `rustls`, `webpki-roots` (CDLA-Permissive-2.0), `aws-lc-sys`, `cxx-build`, `cc`, `tar`, `lzma-rust2`, in cadrum's build script
