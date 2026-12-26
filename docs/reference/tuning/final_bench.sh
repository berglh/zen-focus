#!/bin/bash
# Final benchmark at PPT 180 W / TDC 150 A / EDC 120 A.
#
#   sudo ./final_bench.sh
#
# Sets the limits at runtime, checks them in the PM table, then runs the full core_boost.py
# (single-core and all-core) twice and the cache/stream/memcpy mix once. Before each run it waits
# for the AIO coolant to return to COOLANT_START °C. The limits stay active afterwards; a reboot
# restores the BIOS values. Close other busy programs first (Kiro, browsers, Syncthing).
set -euo pipefail

cd "$(dirname "$0")"
[ "$(id -u)" -eq 0 ] || { echo "run as root: sudo $0"; exit 1; }

PPT=${PPT:-180}; TDC=${TDC:-150}; EDC=${EDC:-120}
COOLANT_START=${COOLANT_START:-38.5}
SETTLE=${SETTLE:-60}
label="final-ppt$PPT-tdc$TDC-edc$EDC"

coolant_file=""
for d in /sys/class/hwmon/hwmon*; do
  if [ "$(cat "$d/name")" = kraken2 ]; then
    for l in "$d"/temp*_label; do
      [ "$(cat "$l")" = Coolant ] && coolant_file=${l%_label}_input
    done
  fi
done

wait_for_coolant() {
  [ -n "$coolant_file" ] || { echo "  no coolant sensor; resting 120 s"; sleep 120; return; }
  local waited=0 milli target
  target=$(awk -v t="$COOLANT_START" 'BEGIN { printf "%d", t * 1000 }')
  while milli=$(cat "$coolant_file"); [ "$milli" -gt "$target" ] && [ "$waited" -lt 600 ]; do
    sleep 10; waited=$((waited + 10))
  done
  echo "  coolant $(awk -v m="$milli" 'BEGIN { printf "%.1f", m / 1000 }') °C after ${waited} s of rest"
}

finish() {
  [ -n "${SUDO_USER:-}" ] && chown "$SUDO_USER": ./"$label"*.csv 2>/dev/null || true
}
trap finish EXIT

echo "=== Setting PPT $PPT W, TDC $TDC A, EDC $EDC A"
python3 set_limits.py --ppt "$PPT" --tdc "$TDC" --edc "$EDC"

echo "=== Letting the system settle for $SETTLE s"
sleep "$SETTLE"

for run in 1 2; do
  echo
  echo "=== Full benchmark, run $run of 2"
  wait_for_coolant
  python3 core_boost.py --csv "$label-run$run.csv"
done

echo
echo "=== Cache/stream/memcpy mix"
wait_for_coolant
python3 core_boost.py --skip-single --allcore-mix --csv "$label-mix.csv"

echo
python3 set_limits.py --show
echo "Done. Results: $(ls "$label"*.csv | wc -l) CSV files named $label-*"
