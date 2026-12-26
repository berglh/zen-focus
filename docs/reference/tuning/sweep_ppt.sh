#!/bin/bash
# Sweep one limit (PPT by default) at runtime and run the all-core test at each value.
#
#   sudo ./sweep_ppt.sh "label" 200 190 180 170 160 150
#   sudo MIX=1 ./sweep_ppt.sh "label-mix" 190 170 150      # the cache/stream/memcpy mix instead
#   sudo LIMIT=edc ./sweep_ppt.sh "label" 160 150 140 130   # sweep EDC (or LIMIT=tdc) instead
#
# The other limits stay as they are: set them first with set_limits.py. Values above the BIOS limit
# may be capped by the firmware. Before
# each run the script waits until the AIO coolant (kraken2 "Coolant") is back at COOLANT_START °C, so
# every run starts from the same loop temperature. At the end the limits are reset to the values
# from before the first change in this boot, and the CSV files are given to the user who ran sudo.
set -euo pipefail

cd "$(dirname "$0")"
[ "$(id -u)" -eq 0 ] || { echo "run as root: sudo $0 $*"; exit 1; }
[ $# -ge 2 ] || { echo "usage: sudo [LIMIT=ppt|tdc|edc] $0 label value [value ...]"; exit 1; }

label=$1; shift
LIMIT=${LIMIT:-ppt}
case $LIMIT in ppt|tdc|edc) ;; *) echo "LIMIT must be ppt, tdc or edc"; exit 1 ;; esac
COOLANT_START=${COOLANT_START:-38.5}   # °C
COOLANT_WAIT_MAX=${COOLANT_WAIT_MAX:-600}  # seconds
SECONDS_PER_RUN=${SECONDS_PER_RUN:-60}
mix=()
[ "${MIX:-0}" = 1 ] && mix=(--allcore-mix)

coolant_file=""
for d in /sys/class/hwmon/hwmon*; do
  if [ "$(cat "$d/name")" = kraken2 ]; then
    for l in "$d"/temp*_label; do
      [ "$(cat "$l")" = Coolant ] && coolant_file=${l%_label}_input
    done
  fi
done

wait_for_coolant() {
  [ -n "$coolant_file" ] || { echo "  no coolant sensor; resting 120 s instead"; sleep 120; return; }
  local waited=0 milli target
  target=$(awk -v t="$COOLANT_START" 'BEGIN { printf "%d", t * 1000 }')
  while milli=$(cat "$coolant_file"); [ "$milli" -gt "$target" ] && [ "$waited" -lt "$COOLANT_WAIT_MAX" ]; do
    sleep 10; waited=$((waited + 10))
  done
  echo "  coolant $(awk -v m="$milli" 'BEGIN { printf "%.1f", m / 1000 }') °C after ${waited} s of rest"
}

cleanup() {
  echo "resetting the limits"
  python3 set_limits.py --reset || true
  [ -n "${SUDO_USER:-}" ] && chown "$SUDO_USER": ./*"$label"*.csv 2>/dev/null || true
}
trap cleanup EXIT

for value in "$@"; do
  echo "=== ${LIMIT^^} $value"
  python3 set_limits.py "--$LIMIT" "$value" || echo "  (${LIMIT^^} $value was not fully applied, see above)"
  wait_for_coolant
  python3 core_boost.py --skip-single "${mix[@]}" --allcore-seconds "$SECONDS_PER_RUN" \
    --csv "$label-$LIMIT$value.csv" | sed -n '/All-core clock/p;/Package (PPT)/p;/^  TDC/p;/Tctl/p;/Coolant/p;/VRM/p;/failed:/p'
done

echo
echo "=== Summary"
printf "%-6s %-7s %-7s %-7s %-10s %-9s %-6s %-5s %-6s\n" "${LIMIT^^}" clock PPT TDC bogo-ops/s ops/MHz Tctl VRM verify
for value in "$@"; do
  f="$label-$LIMIT$value-allcore-summary.csv"
  [ -f "$f" ] || continue
  python3 - "$f" "$value" <<'EOF'
import csv, sys
r = next(csv.DictReader(open(sys.argv[1])))
mhz, ppt = float(r["allcore_avg"]), float(r["ppt_avg"])
bogo = float(r.get("bogo_cpu") or "nan")
print(f"{sys.argv[2]:<6} {mhz:<7.0f} {ppt:<7.1f} {float(r['tdc_avg']):<7.1f} {bogo:<10.0f} {bogo / mhz:<9.3f} "
      f"{float(r['tctl_max']):<6.1f} {r['vrm_max']:<5} {'ok' if r['returncode'] == '0' else r['returncode']}")
EOF
done
