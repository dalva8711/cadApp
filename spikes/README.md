# spikes/: throwaway Phase 1 prototypes

⚠️ **Throwaway code.** Everything here exists only to gather evidence for the Phase 1 ADRs (see `docs/phase-plans/phase-1.md`). It's exempt from the workspace lint and fmt gates and isn't maintained. Only the **measurement and correctness-checking code** gets reviewed. It will be deleted after Phase 2.

Each spike is its own Cargo project, with an empty `[workspace]` table in its `Cargo.toml`. The root `Cargo.toml` excludes `spikes/`, so spike dependencies never touch `crates/` or the root `Cargo.lock`.

## Spikes
| Dir | Purpose | Task |
|---|---|---|
| `hello/` | Checks that the scaffold builds standalone | 1.2 |
| `gpui-viewport/` | Can GPUI host a wgpu viewport? **PASS** via `NativeView` + `CAMetalLayer` (see `docs/specs/ui-spike-results.md`). Run with `MODE=native` or `MODE=surface`. | 1.3 |
| `occt-smoke/` | Do the OCCT wrappers build locally and on CI? | 1.4 |
| `kernel-bench/` | Kernel bake-off K1–K11 (harness plus adapters) | 1.5–1.9 |
| `ui/` | UI bake-off mock screens plus measurement scripts | 1.11–1.13 |
| `solver/` | Sketch solver bake-off S1–S5 | 1.15–1.16 |
| `file-format/` | Project file format prototype | 1.18 |

## Running
```sh
cd spikes/<name> && cargo run --release
```
On CI, run the **Spikes** workflow manually (Actions → Spikes → Run workflow) and enter the spike's directory name.

## Version census (crates.io, 2026-12-14)
### UI frameworks and their wgpu versions
| Framework | Version | Renders through | wgpu version |
|---|---|---|---|
| iced | 0.14.0 | `iced_wgpu` | **wgpu ^27** |
| Slint | 1.19.1 | Optional wgpu backend (`unstable-wgpu-30` or `-29`) | **wgpu ^30** (or ^29.0.4) |
| GPUI | 0.3.0 | **Metal directly** (`objc2-metal`), no wgpu dependency | None. Task 1.3 embeds our wgpu 31 through a `NativeView`-hosted `CAMetalLayer`. |
| egui / egui-wgpu | 0.38.0 | `egui-wgpu` | **wgpu ^30** |
| Latest wgpu | 31.0.1 | — | — |

Implication: none of the frameworks is on wgpu 31. Whichever wins, `cad-render` adopts **that framework's** wgpu version (27 for iced, 30 for Slint or egui).

### Kernel wrappers and their toolchain needs
| Kernel | Crates | Toolchain needs |
|---|---|---|
| truck | `truck-modeling` 0.6.0, `truck-shapeops` 0.4.0, `truck-meshalgo` | Pure Rust. Its optional renderer (`truck-platform`) uses wgpu ^22, which we won't use. |
| monstertruck | `monstertruck-*` 0.4.3 | Pure Rust |
| OCCT | `opencascade` / `opencascade-sys` 0.3.0 | C++ compiler plus CMake. Builds OCCT from source. To be confirmed in task 1.4. |
| OCCT | `cadrum` 0.9.3 | Statically linked OCCT. Toolchain to be confirmed in task 1.4. |
