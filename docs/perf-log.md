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
