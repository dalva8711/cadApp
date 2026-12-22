# Performance log

Measured by the performance-auditor with `scripts/perf-baseline.sh` (adapted from the task 1.12 UI bake-off, `spikes/ui/measure/measure.sh`). Newest entry first. A regression of more than 10% against the previous entry is a blocker.

## Method

- Real hello-cube app, `cargo build --release -p cad-app` (thin LTO, `codegen-units = 1`, `strip = true`), Apple M4, one candidate at a time.
- `uptime` is recorded with every measurement. The script waits up to 10 minutes for a 1-minute load average below 4, and refuses to run while the display is asleep or the screen is locked.
- Cold start: external spawn-to-`FIRST_PRESENT_MS` clock (the app's own value is measured from process start); 1 warm-up, then 10 runs, median and p90 (`RUN_SECS=2`).
- Idle CPU: `PAUSE=1`, `ps %cpu` every 1 s for 30 s, mean.
- fps: 22 s spin run at 1440x900, first 2 s window dropped; mean of the 2 s windows plus the app's own p50/p95 frame time. Peak RSS from `/usr/bin/time -l` in the same run.
- Builds: `cargo clean` then a timed release build, then `touch crates/app/src/main.rs` and a timed rebuild. The build's own load is unavoidable, so the start load is what counts.
- `SELFTEST=1` must print `SELFTEST PASS`.
- Not yet measurable (no feature exists): 500k-triangle fps, sketch solve, parametric rebuild.

## Targets

| Metric | Target |
|---|---|
| Cold start to interactive window | < 1.0 s |
| Release download size | < ~50 MB |
| Idle CPU | ~0% |
| Viewport frame rate | 60+ fps |
| Sketch solve while dragging | < 8 ms (later phase) |
| Parametric rebuild | < 200 ms (later phase) |

## 2026-12-22, commit 1294999 (Phase 2 audit, task 2.41)

macOS 27.2.1, rustc 1.100.1, Apple M4, AC power, 2880x1864 built-in display. Load (1-min) at start: cold 2.6 to 3.4, idle 3.8 to 4.7, fps 2.9 to 3.0, clean build 2.5. macOS XProtect scans were running for part of the session (up to about one core). Each launch of the bundled app used a temporary `CADAPP_CONFIG_DIR` (the gate script shares one among its own launches), with `caffeinate -d` held throughout.

Method changes against the baseline: runtime figures come from the bundled `cadApp.app`, and `FIRST_PRESENT_MS` now means shell and viewport both presented (the baseline: first frame of the hello-cube window).

| Metric | Result | Target | Pass | vs baseline |
|---|---|---|---|---|
| Cold start, gate script (app clock, 10 runs) | median 218.8 ms (202.4 to 232.0) | < 1000 ms and < 231 ms | PASS, 5% margin | +89% (115.5) |
| Cold start, external clock (2 sets of 10) | medians 226.8 and 226.2 ms; p90 229.9 and 236.4; range 214.0 to 244.4 | < 231 ms | PASS, 2% margin | +96% |
| Release binary, stripped (`target/release/cad-app`) | 27.23 MB (27,232,608 B); in bundle 27.07 MB | < ~50 MB | PASS | **+23.5%** (22.06) |
| Idle CPU (`PAUSE=1`, 30 s), empty sidebar | mean 0.01% (one sample of 0.3%), CPU time +0.01 s | ~0% | PASS | same |
| Idle CPU, `SIDEBAR_FIXTURE=typical` | mean 0.00% (max 0.0%) | ~0% | PASS | n/a |
| fps 1440x900, light (22 s) | 59.9; p50 16.66, p95 17.03, max 41.41 ms | 60 | PASS | +1.9% (58.8); re-check was 60.0 |
| fps 1440x900, dark (22 s) | 60.0; p50 16.67, p95 16.90 ms | 60 | PASS | n/a |
| Peak RSS (light / dark) | 101.0 / 106.2 MiB | no target | n/a | +2% / +7% (99.0) |
| Clean release build (separate target dir) | 112.4 s | no target | n/a | +8% (103.9) |
| Incremental release build, touch `cad-app` `main.rs` | 28.0 s, repeat 27.4 s | no target | n/a | **+50%** (18.6) |
| Incremental release build, touch `cad-ui` `lib.rs` | 31.5 s | no target | n/a | n/a |
| CI build time | not available (nothing pushed) | no target | n/a | n/a |

Other figures: bundle zipped for download 12.22 MB; peak memory footprint 275 / 298 MiB (light / dark, not recorded before). `SELFTEST` was not part of this audit.

Regressions over 10% (all within the product targets; accepted by the user on 2026-12-22, so this entry is the new reference; the 231 ms local cold-start limit stays)
- **Cold start, +89 to +96% against the logged 115.5 ms.** Part is not the app's code: the baseline commit, rebuilt and alternated with today's bundle (10 runs each, external clock), gave 142.8 ms against 223.2 ms, so today's like-for-like ratio is 1.56x. The remaining 80 ms is Phase 2: the full shell, settings, menus and a viewport that must also have presented. It was not profiled further (`samply` is not installed). The 231 ms limit has little headroom: single runs went up to 254.6 ms.
- **Binary, +5.18 MB.** From section sizes and `nm` on unstripped builds of 1b5847a and 1294999 (`cargo-bloat` is not installed): `__TEXT` +4.95 MB, of which code +4.10 MB and unwind and exception tables +0.78 MB. Code growth by defining crate (approximate, from symbol names): `gpui` +1.25 MB, `gpui_base` +0.92, `core` generics +0.57, `cad_app` +0.36, `cad_ui` +0.33, `gpui_component` +0.31, `serde_json` +0.08, `sum_tree` and `ropey` +0.09. This is consistent with the components now in use, not with a new large dependency.
- **Incremental build, +50%** (developer time only). The likely cause, not measured, is thin LTO and one codegen unit over a much larger `cad-app` (about 28,600 lines in `cad-app` and `cad-ui` against 1,300 in `cad-app` at the baseline, tests included).

## 2026-12-14, commit 1b5847a (baseline, Phase 1 task 1.26)

macOS 27.2.1, rustc 1.100.1, Apple M4. Measurement load (1-min) at start: build 2.2, cold 3.1, idle 2.3, fps 2.3, selftest 2.2 (all under 4).

| Metric | Result | Target | Pass |
|---|---|---|---|
| Cold start (external, 10 runs) | median 115.5 ms, p90 118.6 ms (min 111.7, max 123.0) | < 1000 ms | PASS |
| Release binary, stripped | 22.06 MB (22,056,752 B) | < ~50 MB | PASS |
| Idle CPU (`PAUSE=1`, 30 s) | mean 0.00% (max 0.0%) | ~0% | PASS |
| fps at 1440x900 | mean 58.6 (windows), 58.8 (overall); p50 16.66 ms, p95 17.08 ms. **Re-check: 60.0 / 60.0 / 60.0 over 3 runs** | >= 60 | **PASS on re-check** (see notes) |
| Peak RSS | 99.0 MB | no target | n/a |
| SELFTEST=1 | SELFTEST PASS | PASS | PASS |
| Clean release build | 103.9 s | no target | n/a |
| Incremental release build (touch `main.rs`) | 18.6 s | no target | n/a |
| CI build time | 5m21s (latest successful run, 49341687749) | no target | n/a |

Notes
- fps: p50 is 16.66 ms, so frames land on the 60 Hz vsync; the mean is pulled below 60 by occasional slow frames (overall max frame 454 ms, probably startup or a compositor stall). Re-check on a longer run; a 120 Hz display would show higher.
- **Re-check (2026-12-14, main session, load 1.9):** 3 × `THEME=light RUN_SECS=12 caffeinate -i target/release/cad-app`. Summaries were fps_mean 60.0, 60.0 and 60.0, with p95 17.08, 16.99 and 17.02 ms and max frame 20.4, 21.1 and 17.9 ms. The 454 ms frame didn't recur, so it was a one-off stall (likely the compositor or display wake in the baseline run), not a steady-state cost. Watch for startup or resize hitches in Phase 3, when the viewport work begins.
- CI: the latest successful run predates the real-stack CI (task 1.25); runs since then have failed or been queued, so this is not a hello-cube figure. Re-record once CI is green.
- A first pass at these numbers was discarded because a parallel review job drove the load average to about 27 (builds) and 7.7 (cold start, p90 203 ms), and the display slept during the fps block. All numbers above are from a clean re-run with `caffeinate`.
- Baseline entry: nothing to compare against yet, no regression flags.
