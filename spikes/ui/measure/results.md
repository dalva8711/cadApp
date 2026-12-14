# 1.12 UI bake-off: raw measurements

Machine: Apple M4 (10 cores), macOS 27.2.1, built-in display at 60 Hz, 2× scale. Toolchain: rustc 1.100.1. Script: `spikes/ui/measure/measure.sh`. Machine-readable rows are in `raw/summary.tsv`, and per-run logs are in `raw/<candidate>/`. Candidates were run strictly one at a time.

"Load" is the 1-minute load average (`sysctl vm.loadavg`), given at the start → end of each block.

## When each measurement was taken
- **2026-12-13, 21:30–21:44 PST:** all three clean builds, all iced runtime blocks, and every binary size.
- **2026-12-14, 08:12–08:19 PST:** all Slint runtime blocks and all GPUI runtime blocks.

The gap exists because the display slept and the screen locked at about 21:44:50. That happened again at about 08:14, between GPUI's cold-start and idle blocks. A locked or sleeping display stops all window rendering: Slint gave `viewport=0x0` and 0 frames. Those runs were discarded and re-taken.

`measure.sh` now refuses to record data (exit 3) when `CGSSessionScreenIsLocked` is set or `CGDisplayIsAsleep` is true. `BLOCKS="idle fps selftest"` re-runs a subset of blocks; that's how GPUI was resumed without repeating its cold-start runs.

## Clean release build (`cargo clean`, then timed `cargo build --release`)
| Candidate | Wall time | Load at start → end (the end value is driven by the build itself) |
|---|---|---|
| iced | 42.0 s | 3.82 → 18.32 |
| Slint | 54.0 s | 3.70 → 16.06 |
| GPUI | 104.0 s | 3.60 → 11.20 |

Notes:
- Slint uses skia-bindings' prebuilt Skia binaries.
- All three use `lto = "thin"`, `codegen-units = 1`, and `strip = true`, the same as the workspace.
- The registry sources were already cached, so there was no network fetch.

## Binary size (release, stripped by the profile; `strip -x` on a copy changes it by less than 50 bytes)
| Candidate | Binary | Bytes | MB (10^6) |
|---|---|---|---|
| iced | `iced-mock` | 9,442,976 | 9.44 |
| Slint | `slint-mock` | 18,157,456 | 18.16 |
| GPUI | `spike-ui-gpui` | 21,746,112 | 21.75 |

## Cold start: 1 warm-up run, then 10 runs with `RUN_SECS=2 THEME=light`
Two clocks are reported:
- **app**: the app's own `FIRST_PRESENT_MS`. Slint and GPUI measure it from the kernel process start time (`proc_pidinfo`). iced measures it from an `Instant` taken in `main()`, so it excludes dyld and pre-main work.
- **ext**: the external wall time from `Popen` until the `FIRST_PRESENT_MS` line arrives on stdout. It is the same clock for all three candidates and includes exec, so it's used for comparison and scoring.

Percentiles are nearest-rank: p90 of 10 is the 9th sorted value.

| Candidate | app median | app p90 | **ext median** | ext p90 | ext min–max | Load |
|---|---|---|---|---|---|---|
| iced | 155.9 | 163.3 | **162.7 ms** | 169.3 | 142.6–170.1 | 3.73 → 2.99 |
| Slint | 181.2 | 187.0 | **181.4 ms** | 187.2 | 173.7–190.6 | 2.33 → 2.79 |
| GPUI | 123.3 | 141.3 | **123.6 ms** | 141.6 | 117.6–146.5 | 2.60 → 2.21 |

Raw values (app/ext ms, in run order):
- iced: 151.8/158.4, 153.9/160.2, 162.8/169.1, 163.3/169.3, 153.9/161.8, 164.1/170.1, 158.4/163.5, 157.8/164.4, 151.9/157.7, 136.3/142.6
- Slint: 176.0/176.2, 181.0/181.2, 180.3/180.6, 183.6/183.8, 173.5/173.7, 181.6/181.9, 190.4/190.6, 187.0/187.2, 173.9/174.1, 181.5/181.7
- GPUI: 141.3/141.6, 146.2/146.5, 134.3/134.5, 123.4/123.6, 117.4/117.6, 121.9/122.2, 123.8/124.0, 123.3/123.6, 118.2/118.4, 122.3/122.6

## Idle CPU: `PAUSE=1`, 3 s settle, then `ps -o %cpu=` every 1 s for 30 s, plus the `ps -o time` delta
| Candidate | Mean %CPU | Max sample | CPU time over 30 s | Load |
|---|---|---|---|---|
| iced | **0.00** | 0.0 | +0.00 s | 2.99 → 2.28 |
| Slint | **0.00** | 0.0 | +0.01 s | 2.79 → 2.43 |
| GPUI | **0.11** | 1.9 (3 non-zero samples out of 30) | +0.06 s (0.2 %) | 2.71 → 2.39 |

**Harness finding (iced):** iced's `RUN_SECS` is implemented as a 120 ms `time::every` subscription. Each tick is a message, and iced redraws the full window after every message, so it redraws at 8.3 fps even when paused. A first pass with `RUN_SECS` set measured **2.74 %**. The idle block therefore launches without `RUN_SECS` and kills the process after sampling, the same way for all three.

This matters for the real app: any periodic iced subscription costs a full-window redraw per tick.

## fps while spinning: 1440×900 window, `RUN_SECS=22`, first 2 s window dropped
The window columns are means over the app's 2 s windows (9–10 windows, about 18–20 s). "App SUMMARY" is the app's whole-run summary.

| Candidate | Mean fps | p50 frame (ms) | p95 frame (ms) | App SUMMARY | Load |
|---|---|---|---|---|---|
| iced | **60.0** | 16.66 | 16.97 | 1314 frames, 60.0 fps, p50 16.66, p95 17.00 | 2.28 → 2.17 |
| Slint | **60.0** | 16.65 | 17.26 | 1314 frames, steady 60.0 fps, p50 16.65, p95 17.24, 0 wgpu errors | 2.43 → 2.69 |
| GPUI | **60.0** | 16.67 | 16.92 | 1265 frames, 60.0 fps, p50 16.67, p95 16.91, p99 17.14, max 21.16 | 2.39 → 1.96 |

All three are vsync-capped at 60 Hz (Fifo), so 60.0 is the ceiling. The Slint row was re-parsed after a regex bug matched `wgpu_cpu_p50` (now fixed in the script).

## Peak RSS (`/usr/bin/time -l` around the 22 s spin run)
| Candidate | Max RSS | Load |
|---|---|---|
| iced | 102,612,992 B (97.9 MiB) | 2.17 |
| Slint | 115,965,952 B (110.6 MiB) | 2.69 |
| GPUI | 101,269,504 B (96.6 MiB) | 1.96 |

## Self-test (`SELFTEST=1`, release binary, default features)
| Candidate | Result | Load |
|---|---|---|
| iced | **PASS**, exit code 0 | 2.16 |
| Slint | **PASS**, exit code 0 (without `a11y-probe`, so the a11y-tree check is skipped) | 2.69 |
| GPUI | **PASS**, exit code 0 | 1.96 |
