#!/usr/bin/env bash
# Task 1.12: UI bake-off measurements (cold start, size, idle CPU, fps, peak RSS,
# self-test, clean release build time). Runs candidates ONE AT A TIME.
#
# Usage:  spikes/ui/measure/measure.sh [build|run|all] [iced slint gpui]
#   build  cargo clean + timed `cargo build --release` per candidate
#   run    all runtime measurements (needs the release binaries)
#   all    build, then run (default)
# Raw logs go to spikes/ui/measure/raw/<candidate>/, one summary line per
# measurement goes to spikes/ui/measure/raw/summary.tsv.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
UI="$(dirname "$HERE")"
RAW="$HERE/raw"
MODE="${1:-all}"; shift || true
CANDS=("${@:-iced slint gpui}"); CANDS=(${CANDS[*]})

COLD_RUNS=10        # measured cold-start runs (after 1 warm-up)
COLD_SECS=2         # RUN_SECS for each cold-start run
IDLE_SECS=30        # idle CPU sampling window
IDLE_SETTLE=3       # seconds to let the window open before sampling
FPS_SECS=22         # spin run; the first 2 s window is dropped -> 20 s measured
LOAD_MAX=4          # wait for 1-min load average below this ...
LOAD_WAIT=600       # ... for at most this many seconds
BLOCKS="${BLOCKS:-size cold idle fps selftest}"   # subset to (re)run, e.g. BLOCKS="idle fps"
want() { case " $BLOCKS " in *" $1 "*) return 0;; esac; return 1; }

bin_of() { case "$1" in iced) echo iced-mock;; slint) echo slint-mock;; gpui) echo spike-ui-gpui;; esac; }
binpath() { echo "$UI/$1/target/release/$(bin_of "$1")"; }
load1() { sysctl -n vm.loadavg | awk '{print $2}'; }
loadstr() { sysctl -n vm.loadavg | awk '{print $2" "$3" "$4}'; }
rec() { printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "load=$(loadstr)" | tee -a "$RAW/summary.tsv"; }

# Windows don't render while the display sleeps or the screen is locked, which
# silently yields 0 fps / no first present. Refuse to measure in that state.
display_ok() {
  ! ioreg -n Root -d1 | grep -q '"CGSSessionScreenIsLocked"=Yes' &&
  python3 -I -c 'import ctypes as c, ctypes.util as u, sys
g=c.CDLL(u.find_library("CoreGraphics")); g.CGMainDisplayID.restype=c.c_uint32; g.CGDisplayIsAsleep.restype=c.c_bool
sys.exit(1 if g.CGDisplayIsAsleep(g.CGMainDisplayID()) else 0)'
}

need_display() { display_ok || { echo "ABORT: display asleep or screen locked; windows will not render"; exit 3; }; }

wait_quiet() {
  local t=0
  while awk -v l="$(load1)" -v m="$LOAD_MAX" 'BEGIN{exit !(l>m)}' && [ $t -lt $LOAD_WAIT ]; do
    echo "  load $(loadstr) > $LOAD_MAX, waiting ($t s)"; sleep 15; t=$((t+15))
  done
  echo "  uptime: $(uptime)"
}

# Launch a binary, return "app_ms ext_ms": the app's FIRST_PRESENT_MS and the
# external wall time from spawn until that line appears on stdout (same clock
# for all candidates; iced's own stamp starts at main(), the others at exec).
first_present() {
  python3 -I - "$1" <<'PY'
import os, subprocess, sys, time
t0 = time.monotonic()
p = subprocess.Popen([sys.argv[1]], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
app = ext = "NA"
for line in p.stdout:
    if line.startswith("FIRST_PRESENT_MS=") and app == "NA":
        ext = "%.1f" % ((time.monotonic() - t0) * 1000); app = line.split("=", 1)[1].strip()
p.wait(); print(app, ext)
PY
}

stats() {  # stdin: numbers -> "median=.. p90=.. min=.. max=.." (nearest-rank)
  sort -g | awk '{v[NR]=$1} END{n=NR; m=(n%2)?v[(n+1)/2]:(v[n/2]+v[n/2+1])/2;
    i=int(0.9*n+0.999); printf "median=%.1f p90=%.1f min=%.1f max=%.1f n=%d", m, v[i], v[1], v[n], n}'
}

do_build() {
  local c=$1; echo "== build $c"; wait_quiet
  (cd "$UI/$c" && cargo clean -q)
  local l0 t0 t1; l0=$(loadstr | tr ' ' '/'); t0=$(python3 -c 'import time;print(time.time())')
  (cd "$UI/$c" && cargo build --release 2>&1) > "$RAW/$c/build.log"
  local rc=$?; t1=$(python3 -c 'import time;print(time.time())')
  rec "$c" build "secs=$(awk -v a="$t0" -v b="$t1" 'BEGIN{printf "%.1f", b-a}') rc=$rc start_load=$l0"
}

do_run() {
  local c=$1 b; b="$(binpath "$c")"; echo "== run $c ($b)"
  [ -x "$b" ] || { echo "missing $b"; return 1; }
  export THEME=light; unset PAUSE SELFTEST RUN_SECS

  if want size; then
  # Binary size (profile has strip=true; strip a copy too to confirm).
  local sz s2; sz=$(stat -f %z "$b"); strip -x -o "$RAW/$c/stripped" "$b" 2>/dev/null; s2=$(stat -f %z "$RAW/$c/stripped"); rm -f "$RAW/$c/stripped"
  rec "$c" size "bytes=$sz MB=$(awk -v s="$sz" 'BEGIN{printf "%.2f", s/1e6}') after_strip_x=$s2"

  fi
  if want cold; then
  # Cold start: 1 warm-up + COLD_RUNS.
  wait_quiet; need_display; : > "$RAW/$c/cold.txt"
  RUN_SECS=$COLD_SECS first_present "$b" > /dev/null
  for i in $(seq "$COLD_RUNS"); do RUN_SECS=$COLD_SECS first_present "$b" | tee -a "$RAW/$c/cold.txt"; sleep 1; done
  rec "$c" cold_app "$(awk '{print $1}' "$RAW/$c/cold.txt" | stats)"
  rec "$c" cold_ext "$(awk '{print $2}' "$RAW/$c/cold.txt" | stats)"

  fi
  if want idle; then
  # Idle CPU: PAUSE=1, sample %CPU every 1 s for IDLE_SECS, plus CPU-time delta.
  # No RUN_SECS here: iced implements it with a 120 ms timer that redraws the
  # window each tick, which would pollute the idle number. Kill instead.
  wait_quiet; need_display
  PAUSE=1 "$b" > "$RAW/$c/idle.log" 2>&1 &
  local pid=$!; sleep "$IDLE_SETTLE"; : > "$RAW/$c/idle_cpu.txt"
  local ct0; ct0=$(ps -o time= -p $pid)
  for i in $(seq "$IDLE_SECS"); do ps -o %cpu= -p $pid >> "$RAW/$c/idle_cpu.txt"; sleep 1; done
  local ct1; ct1=$(ps -o time= -p $pid); kill $pid; wait $pid 2>/dev/null
  rec "$c" idle_cpu "mean_pct=$(awk '{s+=$1} END{printf "%.2f", s/NR}' "$RAW/$c/idle_cpu.txt") max_pct=$(sort -g "$RAW/$c/idle_cpu.txt" | tail -1 | tr -d ' ') cputime=${ct0// /}->${ct1// /}"

  fi
  if want fps; then
  # fps while spinning (1440x900 window) + peak RSS via /usr/bin/time -l.
  wait_quiet; need_display
  RUN_SECS=$FPS_SECS /usr/bin/time -l "$b" > "$RAW/$c/fps.log" 2>&1
  local rss; rss=$(awk '/maximum resident set size/{print $1}' "$RAW/$c/fps.log")
  # Periodic 2 s windows, first one dropped: "fps=.. ... p50=.. p95=.." (slint: frame_p50=..ms)
  local win; win=$(grep -E 'fps= *[0-9]' "$RAW/$c/fps.log" | grep -v SUMMARY | sed -E 's/.*fps= *([0-9.]+) frame_(ms )?p50=([0-9.]+)(ms)? frame_(ms )?p95=([0-9.]+).*/\1 \3 \6/; s/.*fps= *([0-9.]+) frame_ms p50=([0-9.]+) p95=([0-9.]+).*/\1 \2 \3/' | tail -n +2 |
    awk '{f+=$1; a+=$2; b+=$3; n++} END{printf "win_mean_fps=%.1f win_mean_p50=%.2f win_mean_p95=%.2f windows=%d", f/n, a/n, b/n, n}')
  rec "$c" fps "$win"
  rec "$c" fps_summary "$(grep SUMMARY "$RAW/$c/fps.log" | tail -1)"
  rec "$c" peak_rss "bytes=$rss MB=$(awk -v s="$rss" 'BEGIN{printf "%.1f", s/1048576}')"

  fi
  if want selftest; then
  # Self-test.
  need_display
  SELFTEST=1 "$b" > "$RAW/$c/selftest.log" 2>&1 & local sp=$!
  ( sleep 90; kill $sp 2>/dev/null ) 2>/dev/null & local wd=$!
  wait $sp; local rc=$?; kill $wd 2>/dev/null
  rec "$c" selftest "rc=$rc $(grep -o 'SELFTEST [A-Z]*' "$RAW/$c/selftest.log" | head -1)"
  fi
}

for c in "${CANDS[@]}"; do mkdir -p "$RAW/$c"; done
echo "# $(date '+%F %T') $(sysctl -n machdep.cpu.brand_string) $(sw_vers -productVersion) $(rustc --version)" >> "$RAW/summary.tsv"
case "$MODE" in
  build) for c in "${CANDS[@]}"; do do_build "$c"; done ;;
  run)   for c in "${CANDS[@]}"; do do_run "$c"; done ;;
  all)   for c in "${CANDS[@]}"; do do_build "$c"; done
         for c in "${CANDS[@]}"; do do_run "$c"; done ;;
  *) echo "usage: $0 [build|run|all] [iced slint gpui]"; exit 2 ;;
esac
