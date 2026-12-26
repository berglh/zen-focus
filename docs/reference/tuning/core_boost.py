#!/usr/bin/env python3
"""Single-core and all-core boost: run the nop loop (test-cpu) on one core at a time, then an
all-core stress-ng load, and compare the kernel's frequency with the SMU PM table values.

No root is needed: /sys/kernel/ryzen_smu_drv/pm_table and the cpufreq and hwmon files are
readable by all users with the maintainer's ryzen_smu permission change.

Single-core columns
  rank       firmware preferred-core ranking (acpi_cppc/highest_perf), higher boosts higher
  kernel     cpuinfo_avg_freq of the loaded thread (APERF/MPERF), the same as /proc/cpuinfo
  SMU eff    PM table 0x430, the effective clock, about 1 ms per sample
  SMU req    PM table 0x3F0, the clock the firmware targets
  gap        how far the effective clock sits below the target (near 0 at stock settings)
  V core     the loaded core's own voltage (0x2F0), mean and highest sample
  V pkg      the package core voltage (0x02C), highest sample
Max values are the highest single sample. The kernel's samples are noisy (each one covers a short
window), so its max overstates the clock; the mean and the SMU values are the better guide.

All-core phase
  By default every thread runs stress-ng's matrixprod with --verify, which keeps all cores busy
  with dense maths. --allcore-mix uses the original cache, stream and memcpy mix instead; those
  workers wait on memory a lot, so they show less about boost. The first --allcore-settle seconds
  are left out of the statistics, while the clocks settle.
  Reported: the all-core clock (mean of the 16 cores' effective clock per sample) as min/avg/max,
  each core's min/avg/max, package power (PPT used), the PPT, TDC and EDC values against their
  limits with the share of time spent at the limit, Tctl and the CCD temperatures (k10temp), and
  the VRM temperature (asusec, when the board has it).

Only PM table version 0x380805 (Vermeer, Ryzen 5000) is supported: other versions put the values
at other offsets, and the script refuses them rather than print wrong numbers.
"""
import argparse
import csv
import os
import shutil
import signal
import statistics
import struct
import subprocess
import sys
import time

SMU = "/sys/kernel/ryzen_smu_drv/"
CPU = "/sys/devices/system/cpu/"
HWMON = "/sys/class/hwmon/"

# Vermeer table (version 0x380805), measured on a 5950X
VERMEER = 0x00380805
# Per-core arrays (16 floats each)
OFF_EFF, OFF_REQ, OFF_C0, OFF_POWER, OFF_TEMP = 0x430, 0x3F0, 0x470, 0x2B0, 0x330
OFF_VOLT = 0x2F0            # per-core voltage (V)
# Package core voltage (V). The upstream ryzen_smu script calls it the SVI2 voltage.
OFF_VCORE = 0x02C
# Package values: (limit, value)
OFF_PPT = (0x000, 0x004)    # W, the value is package power
OFF_TDC = (0x008, 0x00C)    # A
OFF_EDC = (0x020, 0x024)    # A, reads 0 under some BIOS settings
OFF_THERMAL = (0x010, 0x014)  # °C
OFF_CORE_POWER, OFF_SOC_POWER = 0x060, 0x064

# A value at 98% of its limit or more counts as "at the limit"
AT_LIMIT = 0.98

STRESS_MATRIX = ["--cpu", "0", "--cpu-method", "matrixprod", "--verify", "--metrics-brief"]
STRESS_MIX = ["--cpu", "32", "--cpu-method", "matrixprod", "--cache", "16", "--cache-level", "3",
              "--stream", "4", "--memcpy", "4", "--verify", "--metrics-brief"]


def read_text(path):
    with open(path) as f:
        return f.read().strip()


def f32(table, offset):
    return struct.unpack_from("<f", table, offset)[0]


def pm_table():
    with open(SMU + "pm_table", "rb") as f:
        return f.read()


def physical_cores():
    """(core_id, first logical cpu) for every core, ordered by core_id"""
    cores = {}
    for name in os.listdir(CPU):
        if name.startswith("cpu") and name[3:].isdigit():
            try:
                core = int(read_text(f"{CPU}{name}/topology/core_id"))
            except OSError:
                continue
            cpu = int(name[3:])
            cores[core] = min(cpu, cores.get(core, cpu))
    return sorted(cores.items())


def ranking(cpu):
    try:
        return int(read_text(f"{CPU}cpu{cpu}/acpi_cppc/highest_perf"))
    except (OSError, ValueError):
        return None


def kernel_mhz(cpu):
    base = f"{CPU}cpu{cpu}/cpufreq/"
    for name in ("cpuinfo_avg_freq", "scaling_cur_freq"):
        try:
            return int(read_text(base + name)) / 1000.0
        except (OSError, ValueError):
            pass
    return float("nan")


def kernel_max():
    try:
        return int(read_text(CPU + "cpu0/cpufreq/cpuinfo_max_freq")) / 1000.0
    except (OSError, ValueError):
        return float("nan")


def hwmon_sensor(chip, label):
    """The *_input path of the sensor with this label on the chip with this name, or None.
    hwmon numbers change between boots, so chips are found by name."""
    try:
        dirs = os.listdir(HWMON)
    except OSError:
        return None
    for d in dirs:
        base = HWMON + d + "/"
        try:
            if read_text(base + "name") != chip:
                continue
            for name in os.listdir(base):
                if name.endswith("_label") and read_text(base + name) == label:
                    return base + name[: -len("_label")] + "_input"
        except OSError:
            continue
    return None


def read_milli(path):
    if path is None:
        return None
    try:
        return int(read_text(path)) / 1000.0
    except (OSError, ValueError):
        return None


def measure(core, cpu, nop, seconds, settle, interval):
    load = subprocess.Popen(["taskset", "-c", str(cpu), nop],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        time.sleep(settle)
        samples = []
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            t = pm_table()
            i = core * 4
            samples.append((kernel_mhz(cpu), f32(t, OFF_EFF + i) * 1000, f32(t, OFF_REQ + i) * 1000,
                            f32(t, OFF_C0 + i), f32(t, OFF_POWER + i), f32(t, OFF_TEMP + i),
                            f32(t, OFF_VOLT + i), f32(t, OFF_VCORE)))
            time.sleep(interval)
    finally:
        load.kill()
        load.wait()
    return samples


def single_core(a, cores):
    head = (f"{'core':>4} {'cpu':>3} {'rank':>4} | {'kernel mean':>11} {'max':>5} | "
            f"{'SMU eff mean':>12} {'max':>5} | {'SMU req mean':>12} {'max':>5} | "
            f"{'gap':>5} {'C0':>5} {'W':>5} {'°C max':>6} | {'V core':>6} {'max':>6} {'V pkg max':>9}")
    print("\nSINGLE CORE (nop loop on one core at a time)")
    print(head)
    print("-" * len(head))

    rows = []
    for core, cpu in cores:
        s = measure(core, cpu, a.nop, a.seconds, a.settle, a.interval)
        col = list(zip(*s))
        kmean, kmax = statistics.fmean(col[0]), max(col[0])
        emean, emax = statistics.fmean(col[1]), max(col[1])
        rmean, rmax = statistics.fmean(col[2]), max(col[2])
        row = {
            "core": core, "cpu": cpu, "rank": ranking(cpu),
            "kernel_mean": kmean, "kernel_max": kmax,
            "eff_mean": emean, "eff_max": emax,
            "req_mean": rmean, "req_max": rmax,
            "gap_pct": (rmean - emean) / rmean * 100 if rmean else 0.0,
            "c0_mean": statistics.fmean(col[3]),
            "power_mean": statistics.fmean(col[4]),
            "temp_max": max(col[5]),
            "vcore_mean": statistics.fmean(col[6]),
            "vcore_max": max(col[6]),
            "vpkg_max": max(col[7]),
            "samples": len(s),
        }
        rows.append(row)
        print(f"{core:4d} {cpu:3d} {row['rank'] or '-':>4} | {kmean:11.0f} {kmax:5.0f} | "
              f"{emean:12.0f} {emax:5.0f} | {rmean:12.0f} {rmax:5.0f} | "
              f"{row['gap_pct']:4.1f}% {row['c0_mean']:5.1f} {row['power_mean']:5.1f} {row['temp_max']:6.1f} | "
              f"{row['vcore_mean']:6.3f} {row['vcore_max']:6.3f} {row['vpkg_max']:9.3f}",
              flush=True)
        if row["c0_mean"] < 95:
            print(f"     note: core {core} was only {row['c0_mean']:.0f}% busy; the load may not have run there")
        time.sleep(a.rest)

    best = max(rows, key=lambda r: r["eff_mean"])
    print(f"\nHighest sustained effective clock: core {best['core']} at {best['eff_mean']:.0f} MHz "
          f"(peak sample {best['eff_max']:.0f} MHz, ranking {best['rank']})")
    return rows


def stop(process):
    """Stop stress-ng and its workers (they share its process group)"""
    if process.poll() is not None:
        return
    try:
        os.killpg(process.pid, signal.SIGTERM)
        process.wait(timeout=10)
    except (ProcessLookupError, subprocess.TimeoutExpired):
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait()


def all_core(a, cores):
    stress = shutil.which("stress-ng")
    if stress is None:
        print("\nALL CORE: skipped, stress-ng is not installed (sudo apt install stress-ng)")
        return None, []

    args = [stress] + (STRESS_MIX if a.allcore_mix else STRESS_MATRIX) + ["--timeout", f"{a.allcore_seconds:g}s"]
    sensors = {
        "tctl": hwmon_sensor("k10temp", "Tctl"),
        "tccd1": hwmon_sensor("k10temp", "Tccd1"),
        "tccd2": hwmon_sensor("k10temp", "Tccd2"),
        "vrm": hwmon_sensor("asusec", "VRM"),
        # Liquid temperature of an NZXT Kraken AIO (kraken2 driver); a warmer loop means more
        # leakage, so a lower clock at the same power
        "coolant": hwmon_sensor("kraken2", "Coolant"),
    }
    print(f"\nALL CORE ({'cache/stream/memcpy mix' if a.allcore_mix else 'matrixprod on every thread'}, "
          f"{a.allcore_seconds:g} s, first {a.allcore_settle:g} s left out)")
    print("  " + " ".join(args[1:]))
    missing = [k for k, v in sensors.items() if v is None]
    if missing:
        print(f"  sensors not found: {', '.join(missing)}")

    process = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                               start_new_session=True)
    samples = []
    start = time.monotonic()
    try:
        while process.poll() is None:
            t = pm_table()
            now = time.monotonic() - start
            per_core = [f32(t, OFF_EFF + core * 4) * 1000 for core, _ in cores]
            samples.append({
                "t": now,
                "allcore_mhz": statistics.fmean(per_core),
                "req_mhz": statistics.fmean(f32(t, OFF_REQ + core * 4) * 1000 for core, _ in cores),
                "per_core": per_core,
                "kernel_mhz": statistics.fmean(kernel_mhz(cpu) for _, cpu in cores),
                "c0": statistics.fmean(f32(t, OFF_C0 + core * 4) for core, _ in cores),
                "vcore": statistics.fmean(f32(t, OFF_VOLT + core * 4) for core, _ in cores),
                "vpkg": f32(t, OFF_VCORE),
                "ppt": f32(t, OFF_PPT[1]), "ppt_limit": f32(t, OFF_PPT[0]),
                "tdc": f32(t, OFF_TDC[1]), "tdc_limit": f32(t, OFF_TDC[0]),
                "edc": f32(t, OFF_EDC[1]), "edc_limit": f32(t, OFF_EDC[0]),
                "core_power": f32(t, OFF_CORE_POWER), "soc_power": f32(t, OFF_SOC_POWER),
                "smu_temp": f32(t, OFF_THERMAL[1]), "thermal_limit": f32(t, OFF_THERMAL[0]),
                **{k: read_milli(v) for k, v in sensors.items()},
            })
            time.sleep(a.interval)
    finally:
        stop(process)
    output = process.stdout.read() if process.stdout else ""

    kept = [s for s in samples if s["t"] >= a.allcore_settle]
    if not kept:
        print("  no samples after the settle time; is --allcore-seconds longer than --allcore-settle?")
        return None, samples

    def stats(key):
        values = [s[key] for s in kept if s[key] is not None]
        if not values:
            return None
        return min(values), statistics.fmean(values), max(values)

    def at_limit(value, limit):
        pairs = [(s[value], s[limit]) for s in kept if s[limit]]
        if not pairs:
            return None
        return 100.0 * sum(1 for v, l in pairs if v >= AT_LIMIT * l) / len(pairs)

    clock = stats("allcore_mhz")
    requested = stats("req_mhz")
    print(f"\n  All-core clock (SMU effective, mean of {len(cores)} cores):  "
          f"min {clock[0]:.0f}  avg {clock[1]:.0f}  max {clock[2]:.0f} MHz   "
          f"(requested avg {requested[1]:.0f}, kernel avg {stats('kernel_mhz')[1]:.0f} MHz, "
          f"C0 avg {stats('c0')[1]:.0f}%)")

    # Once a package limit is reached the firmware runs every core at one common clock, so the
    # per-core table is only printed when the cores actually differ
    per_core_rows = []
    for index, (core, _) in enumerate(cores):
        values = [s["per_core"][index] for s in kept]
        per_core_rows.append((core, min(values), statistics.fmean(values), max(values)))
    spread = max(r[2] for r in per_core_rows) - min(r[2] for r in per_core_rows)
    if spread < 5:
        print(f"  Every core ran at the same clock (average spread {spread:.1f} MHz), as the firmware "
              f"does when a package limit holds")
    else:
        print(f"\n  {'core':>4} {'min':>6} {'avg':>6} {'max':>6}  MHz")
        for row in per_core_rows:
            print(f"  {row[0]:4d} {row[1]:6.0f} {row[2]:6.0f} {row[3]:6.0f}")

    print(f"\n  {'':16} {'min':>7} {'avg':>7} {'max':>7}   {'limit':>6}  at limit")
    for name, key, limit_key, unit in (("Package (PPT)", "ppt", "ppt_limit", "W"),
                                       ("TDC", "tdc", "tdc_limit", "A"),
                                       ("EDC", "edc", "edc_limit", "A")):
        s, limit = stats(key), kept[-1][limit_key]
        # The EDC "used" field always equals the limit, so time at the limit cannot be measured
        share = None if key == "edc" else at_limit(key, limit_key)
        limit_text = f"{limit:6.0f}" if limit else "     -"
        if key == "edc":
            share_text = "  (not measurable: the field reports the limit)"
        else:
            share_text = f"{share:5.0f}% of the time" if share is not None else "  (limit not reported)"
        print(f"  {name + ' ' + unit:16} {s[0]:7.1f} {s[1]:7.1f} {s[2]:7.1f}   {limit_text}  {share_text}")
    for name, key in (("Core power W", "core_power"), ("SoC power W", "soc_power"),
                      ("Core V (mean)", "vcore"), ("Package core V", "vpkg")):
        s = stats(key)
        digits = 3 if key in ("vcore", "vpkg") else 1
        print(f"  {name:16} {s[0]:7.{digits}f} {s[1]:7.{digits}f} {s[2]:7.{digits}f}")
    for name, key in (("Tctl °C", "tctl"), ("Tccd1 °C", "tccd1"), ("Tccd2 °C", "tccd2"),
                      ("SMU temp °C", "smu_temp"), ("VRM °C", "vrm"), ("Coolant °C", "coolant")):
        s = stats(key)
        if s:
            extra = f"   {kept[-1]['thermal_limit']:6.0f}  thermal limit" if key == "smu_temp" else ""
            print(f"  {name:16} {s[0]:7.1f} {s[1]:7.1f} {s[2]:7.1f}{extra}")

    lines = [l for l in output.splitlines() if "metrc" in l or "fail" in l.lower() or "error" in l.lower()
             or "successful" in l or "passed" in l]
    # Work done, from stress-ng's metrics: bogo-ops per second (real time) for each stressor. A higher
    # clock does not always mean more work: a current limit can also throttle instructions per clock.
    throughput = {}
    for line in output.splitlines():
        fields = line.split("] ", 1)[-1].split()
        if len(fields) >= 6 and fields[0] in ("cpu", "cache", "stream", "memcpy"):
            try:
                throughput[fields[0]] = float(fields[5])
            except ValueError:
                pass
    if lines:
        print("\n  stress-ng:")
        for line in lines:
            print("   " + line.split("] ", 1)[-1])
    if process.returncode not in (0, None, -signal.SIGTERM):
        print(f"  stress-ng exited with code {process.returncode}: check the output for verify failures")

    if throughput:
        print("  Work done (bogo-ops/s): " + ", ".join(f"{k} {v:.1f}" for k, v in throughput.items()))
    summary = {
        "allcore_min": clock[0], "allcore_avg": clock[1], "allcore_max": clock[2],
        "req_avg": requested[1],
        **{f"bogo_{k}": v for k, v in throughput.items()},
        "ppt_avg": stats("ppt")[1], "ppt_max": stats("ppt")[2], "ppt_limit": kept[-1]["ppt_limit"],
        "tdc_avg": stats("tdc")[1], "tdc_limit": kept[-1]["tdc_limit"],
        "edc_avg": stats("edc")[1], "edc_limit": kept[-1]["edc_limit"],
        "tctl_max": (stats("tctl") or (None, None, None))[2],
        "vrm_max": (stats("vrm") or (None, None, None))[2],
        "vcore_avg": stats("vcore")[1], "vpkg_max": stats("vpkg")[2],
        "coolant_start": kept[0]["coolant"], "coolant_max": (stats("coolant") or (None, None, None))[2],
        "returncode": process.returncode,
    }
    return summary, samples


def stem(path):
    return path[:-4] if path.lower().endswith(".csv") else path


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--cores", help="comma-separated core ids for the single-core phase, default all")
    p.add_argument("--seconds", type=float, default=6.0, help="measuring time per core (default 6)")
    p.add_argument("--settle", type=float, default=1.5, help="load time before measuring (default 1.5)")
    p.add_argument("--rest", type=float, default=3.0, help="idle time between cores (default 3)")
    p.add_argument("--interval", type=float, default=0.1, help="time between samples (default 0.1)")
    p.add_argument("--nop", default=os.path.join(here, "test-cpu"), help="the nop loop binary")
    p.add_argument("--skip-single", action="store_true", help="only run the all-core phase")
    p.add_argument("--skip-allcore", action="store_true", help="only run the single-core phase")
    p.add_argument("--allcore-seconds", type=float, default=60.0, help="all-core run time (default 60)")
    p.add_argument("--allcore-settle", type=float, default=5.0,
                   help="all-core seconds left out of the statistics (default 5)")
    p.add_argument("--allcore-mix", action="store_true",
                   help="use the cache/stream/memcpy mix instead of matrixprod only")
    p.add_argument("--csv", help="write the single-core results here; the all-core samples go to "
                                 "<name>-allcore.csv and its summary to <name>-allcore-summary.csv")
    a = p.parse_args()

    if not os.path.exists(SMU + "pm_table"):
        sys.exit("ryzen_smu is not loaded (no " + SMU + "pm_table)")
    version = struct.unpack("<I", open(SMU + "pm_table_version", "rb").read(4))[0]
    if version != VERMEER:
        sys.exit(f"PM table version 0x{version:08x} is not supported (only 0x{VERMEER:08x}, Vermeer)")
    if not a.skip_single and not os.access(a.nop, os.X_OK):
        sys.exit(f"nop loop not found: {a.nop} (build it with: gcc -O0 -o test-cpu nop.c)")

    all_cores = physical_cores()
    cores = all_cores
    if a.cores:
        wanted = {int(c) for c in a.cores.split(",")}
        cores = [(core, cpu) for core, cpu in all_cores if core in wanted]

    print(f"PM table 0x{version:08x}, max boost {kernel_max():.0f} MHz, sampling every {a.interval:g} s")

    rows = [] if a.skip_single else single_core(a, cores)

    summary, samples = (None, []) if a.skip_allcore else all_core(a, all_cores)

    if a.csv:
        if rows:
            with open(a.csv, "w", newline="") as f:
                w = csv.DictWriter(f, fieldnames=list(rows[0]))
                w.writeheader()
                w.writerows(rows)
            print(f"\nwrote {a.csv}")
        if samples:
            path = stem(a.csv) + "-allcore.csv"
            base = [k for k in samples[0] if k != "per_core"]
            with open(path, "w", newline="") as f:
                w = csv.writer(f)
                w.writerow(base + [f"core{core}_mhz" for core, _ in all_cores])
                for s in samples:
                    w.writerow([s[k] for k in base] + [f"{v:.0f}" for v in s["per_core"]])
            print(f"wrote {path}")
        if summary:
            path = stem(a.csv) + "-allcore-summary.csv"
            with open(path, "w", newline="") as f:
                w = csv.DictWriter(f, fieldnames=list(summary))
                w.writeheader()
                w.writerow(summary)
            print(f"wrote {path}")


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit("\ninterrupted")
