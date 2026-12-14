# Kernel benchmark (Phase 1, Spike B)

Evidence for ADR 0003 (geometry kernel). The method and cases K1–K11 are added in task 1.5. The results are in the sections below.

## 1.4 OCCT build smoke test (risk gate)

Measured 2026-12-14 on an Apple M4 (local) and GitHub `macos-latest` (CI). Spike code: `spikes/occt-smoke/{opencascade,cadrum}`. Each test builds a 40×30×20 mm box, fillets all 12 edges with r = 3, computes the volume, and exports STEP.

| | `opencascade` 0.3.0 (opencascade-rs) | `cadrum` 0.9.3 |
|---|---|---|
| License (wrapper / OCCT) | LGPL-2.1 / LGPL-2.1 + exception | MIT / LGPL-2.1 + exception |
| OCCT version | 7.8.1, **compiled from source** | 8.0.2, **prebuilt static library downloaded at build time** (a `source` feature builds from official OCCT sources instead) |
| Toolchain needs | C++ compiler plus **CMake**. CMake 4.x needs `CMAKE_POLICY_VERSION_MINIMUM=3.5` (set in `.cargo/config.toml`). CMake was installed locally with Homebrew for this spike. | Network access at build time; no CMake (unless built with `source`) |
| Clean build, local release | 445 s (2,616 CPU-s, 1.3 GB build tree) | 20.7 s |
| Incremental build, local | 0.4 s | 2.8 s |
| CI, uncached | **1,688 s (28.1 min)**, just under the 30 min gate | 90 s |
| CI, cached | 9 s | 40 s |
| Binary size delta (stripped, against a 343 KB hello world) | +19.2 MB | +18.9 MB |
| Filleted box volume | 23,340.849375 mm³, **relative error 0.0** (through `opencascade-sys`, since the high-level API has no volume function) | 23,340.849375 mm³, **relative error 0.0**, locally and on CI |
| STEP export | Works (about 63.5 KB) | Works (about 63.5 KB) |
| Impossible fillet (r = 50) | **Aborts the process.** `libc++abi: terminating due to uncaught exception of type StdFail_NotDone` (exit 134) from the high-level `Shape::fillet`. Surviving requires going down to `opencascade-sys` with manual `IsDone()` checks. | **Typed error** `Err(Fillet("radius=50 does not fit…"))`, and the process keeps running |

### Verdict
- **cadrum: viable, and passes the gate.** It builds fast, returns typed errors, and its volume is exact.
  - **Supply-chain note:** by default its build script downloads the prebuilt OCCT from the wrapper author's GitHub releases (`github.com/lzpel/cadrum/releases`) **without checksum verification**.
  - ADR 0003 must choose between three mitigations: build with the `source` feature from official `Open-Cascade-SAS/OCCT` tags (needs CMake and gives OCCT-scale build times), pin the release and verify its hash, or vendor the release.
- **opencascade (opencascade-rs): fails the K11 crash-safety gate as shipped.** Its high-level API lets C++ exceptions abort the process. It also passes the build-time gate only barely, at 28.1 of 30 min uncached, and has no volume API. It's kept only as a fallback reference. Tasks 1.8–1.9 use **cadrum** as the OCCT adapter.
- Both add about 19 MB stripped. That fits the ~50 MB download target, but it uses a large share of it.
