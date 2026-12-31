#!/usr/bin/env python3
"""V/F sweep: cap the socket boost limit via HSMP 0x9, load cores with a noop loop,
and record per-core frequency, voltage, temperature, and package power at each step.

At each frequency the sweep starts with all cores (or one CCD in --ccd mode) and
halves the core count until the loaded cores actually reach the target frequency.
This finds the power-limit knee: the maximum core count that sustains each frequency.

    sudo python3 vf_sweep.py --csv sweep.csv
    sudo python3 vf_sweep.py --ccd 0 --csv ccd0.csv
    sudo python3 vf_sweep.py --start 5700 --stop 3400 --step 100

Appends to the CSV after each iteration, so an interrupted sweep keeps its data.
Restores the boost limit on exit (SIGINT included).

Ref: https://skatterbencher.com/2025/04/15/making-a-ryzen-9000-v-f-curve/
Ref: https://github.com/wannaknowhys/zenstates-c/blob/main/zenstates-hsmp.c
TODO: Try other testing binaries
"""
import argparse
import csv
import os
import signal
import statistics
import struct
import subprocess
import sys
import time

SMU = "/sys/kernel/ryzen_smu_drv/"
CPU = "/sys/devices/system/cpu/"

# Vermeer (5950X) PM table 0x380805, 2288 bytes
VERMEER = 0x00380805
N_CORES = 16  # physical cores (2 CCDs x 8)

# Per-core arrays: byte offset, 16 floats, stride 4
OFF_EFF = 0x430       # effective frequency (MHz)
OFF_REQ = 0x3F0       # requested frequency (MHz)
OFF_C0 = 0x470        # C0 residency (%)
OFF_POWER = 0x2B0     # per-core power (W)
OFF_TEMP = 0x330      # per-core temperature (°C)
OFF_VOLT = 0x2F0      # per-core voltage (V)
# Package scalars
OFF_VCORE = 0x02C     # package core voltage (V)
OFF_PPT = (0x000, 0x004)
OFF_TDC = (0x008, 0x00C)
OFF_EDC = (0x020, 0x024)
OFF_THERMAL = (0x010, 0x014)
OFF_CORE_POWER = 0x060
OFF_SOC_POWER = 0x064

# HSMP
HSMP_SET_BOOST = 0x09  # SetBoostLimitSocket, arg = MHz
HSMP_GET_BOOST = 0x0A  # GetBoostLimit, in: apic id, out: MHz


def f32(table, offset):
    return struct.unpack_from("<f", table, offset)[0]


def pm_table():
    with open(SMU + "pm_table", "rb") as f:
        return f.read()


def read_text(path):
    with open(path) as f:
        return f.read().strip()


def physical_cores():
    """(core_id, first logical cpu) for every physical core, sorted by core_id."""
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


def ccd_of(core):
    """CCD index (0 or 1) for a physical core on a 2-CCD part."""
    return core // 8


def set_boost(mhz):
    """Set the socket-wide boost limit via HSMP 0x9."""
    with open(SMU + "smu_args", "wb") as f:
        f.write(struct.pack("<6I", mhz, 0, 0, 0, 0, 0))
    with open(SMU + "hsmp_smu_cmd", "wb") as f:
        f.write(struct.pack("<I", HSMP_SET_BOOST))
    with open(SMU + "hsmp_smu_cmd", "rb") as f:
        status = struct.unpack("<I", f.read(4))[0]
    return status == 1


def get_boost():
    """Read the current socket boost limit via HSMP 0xA."""
    with open(SMU + "smu_args", "wb") as f:
        f.write(struct.pack("<6I", 0, 0, 0, 0, 0, 0))
    with open(SMU + "hsmp_smu_cmd", "wb") as f:
        f.write(struct.pack("<I", HSMP_GET_BOOST))
    with open(SMU + "hsmp_smu_cmd", "rb") as f:
        status = struct.unpack("<I", f.read(4))[0]
    if status != 1:
        return None
    with open(SMU + "smu_args", "rb") as f:
        return struct.unpack("<I", f.read(4))[0]


def sample_all():
    """Read all per-core and package values from the PM table. Returns a dict."""
    t = pm_table()
    d = {
        "ppt": f32(t, OFF_PPT[1]), "ppt_limit": f32(t, OFF_PPT[0]),
        "tdc": f32(t, OFF_TDC[1]), "tdc_limit": f32(t, OFF_TDC[0]),
        "edc": f32(t, OFF_EDC[1]), "edc_limit": f32(t, OFF_EDC[0]),
        "smu_temp": f32(t, OFF_THERMAL[1]),
        "core_power": f32(t, OFF_CORE_POWER),
        "soc_power": f32(t, OFF_SOC_POWER),
        "vpkg": f32(t, OFF_VCORE),
    }
    for i in range(N_CORES):
        off = i * 4
        d[f"core{i}_eff"] = f32(t, OFF_EFF + off) * 1000
        d[f"core{i}_v"] = f32(t, OFF_VOLT + off)
        d[f"core{i}_t"] = f32(t, OFF_TEMP + off)
        d[f"core{i}_p"] = f32(t, OFF_POWER + off)
        d[f"core{i}_c0"] = f32(t, OFF_C0 + off)
        # d[f"core{i}_req"] = f32(t, OFF_REQ + off) * 1000
    return d


def run_noop(loaded_cpus, nop_bin, settle, seconds):
    """Spawn noop on the given CPUs, settle, sample, then kill. Returns list of samples."""
    procs = []
    for cpu in loaded_cpus:
        procs.append(subprocess.Popen(
            ["taskset", "-c", str(cpu), nop_bin],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))

    # --- debug: confirm they're alive ---
    time.sleep(0.2)
    for cpu, p in zip(loaded_cpus, procs):
        if p.poll() is not None:
            print(f"  ERROR: noop on cpu {cpu} exited immediately (code {p.returncode})")
    # ------------------------------------

    try:
        time.sleep(settle)
        samples = []
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            samples.append(sample_all())
            time.sleep(0.1)
    finally:
        for p in procs:
            p.kill()
        for p in procs:
            p.wait()
    return samples


def mean_of(samples, key):
    vals = [s[key] for s in samples]
    return statistics.fmean(vals)

def csv_header():
    return ["freq_target", "cores_loaded", "hit", "loaded", "core_id",
            "eff", "v", "t", "p", "c0",
            "ppt", "tdc", "edc", "vpkg", "core_power", "soc_power", "smu_temp"]

def append_csv(path, header, row):
    new = not os.path.exists(path)
    with open(path, "a", newline="") as f:
        w = csv.DictWriter(f, fieldnames=header)
        if new:
            w.writeheader()
        w.writerow(row)


def sweep(a, all_cores):
    """Run the V/F sweep. Returns nothing; appends to a.csv."""
    cores = all_cores
    if a.ccd is not None:
        cores = [(c, cpu) for c, cpu in all_cores if ccd_of(c) == a.ccd]
        print(f"CCD {a.ccd} mode: {len(cores)} cores (core_id {cores[0][0]}-{cores[-1][0]})")
    else:
        print(f"All-core mode: {len(cores)} cores")

    header = csv_header()
    n_start = len(cores)
    print(f"Sweep: {a.start} -> {a.stop} MHz, step {a.step}, "
          f"settle {a.settle}s, measure {a.seconds}s, tolerance {a.tolerance} MHz")
    print(f"CSV: {a.csv}")
    print()

    # Read current boost limit as the restore value
    restore = get_boost()
    if restore is None:
        sys.exit("could not read current boost limit; aborting")
    print(f"Current boost limit: {restore} MHz (will restore on exit)")
    print()

    freqs = list(range(a.start, a.stop - 1, -a.step))

    try:
        for target in freqs:
            if not set_boost(target):
                print(f"{target} MHz: SET FAILED, skipping")
                continue

            # Halve core count until the target is hit
            n = n_start
            while n >= 1:
                any_hit = False
                for offset in range(0, n_start, n):
                    loaded = cores[offset:offset + n]
                    loaded_cpus = [cpu for _, cpu in loaded]
                    loaded_core_ids = [c for c, _ in loaded]

                    samples = run_noop(loaded_cpus, a.nop, a.settle, a.seconds)

                    eff_means = [mean_of(samples, f"core{c}_eff") for c in loaded_core_ids]
                    hit = all(abs(e - target) <= a.tolerance for e in eff_means)
                    any_hit = any_hit or hit

                    # Instead emit one row per core
                    row_base = {
                        "freq_target": target, "cores_loaded": n, "hit": int(hit),
                        "ppt": round(mean_of(samples, "ppt"), 3),
                        "tdc": round(mean_of(samples, "tdc"), 3),
                        "edc": round(mean_of(samples, "edc"), 3),
                        "vpkg": round(mean_of(samples, "vpkg"), 4),
                        "core_power": round(mean_of(samples, "core_power"), 3),
                        "soc_power": round(mean_of(samples, "soc_power"), 3),
                        "smu_temp": round(mean_of(samples, "smu_temp"), 2),
                    }
                    loaded_set = set(loaded_core_ids)
                    for i in range(N_CORES):
                        row = {**row_base, "core_id": i, "loaded": int(i in loaded_set),
                            "eff": round(mean_of(samples, f"core{i}_eff"), 1),
                            "v": round(mean_of(samples, f"core{i}_v"), 4),
                            "t": round(mean_of(samples, f"core{i}_t"), 1),
                            "p": round(mean_of(samples, f"core{i}_p"), 3),
                            "c0": round(mean_of(samples, f"core{i}_c0"), 1)}
                        append_csv(a.csv, header, row)

                    # Print summary line
                    v_mean = statistics.fmean(mean_of(samples, f"core{c}_v") for c in loaded_core_ids)
                    p_mean = mean_of(samples, "ppt")
                    tag = "HIT " if hit else "MISS"
                    print(f"  {target:5d} MHz  n={n:2d}  {tag}  "
                        f"V={v_mean:.3f} V  PPT={p_mean:.1f} W  "
                        f"eff={statistics.fmean(eff_means):.0f} MHz",
                        flush=True)
                if any_hit or n == 1:
                    break
                n = n // 2

            time.sleep(a.rest)

    except KeyboardInterrupt:
        print("\nInterrupted — restoring boost limit")
    finally:
        if restore:
            set_boost(restore)
            print(f"Boost limit restored to {restore} MHz")


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    p = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--start", type=int, default=5700, help="highest frequency (MHz, default 5700)")
    p.add_argument("--stop", type=int, default=3400, help="lowest frequency (MHz, default 3400)")
    p.add_argument("--step", type=int, default=100, help="frequency step (MHz, default 100)")
    p.add_argument("--ccd", type=int, choices=[0, 1],
                   help="test one CCD only (0 or 1); default is all cores")
    p.add_argument("--seconds", type=float, default=4.0,
                   help="measurement time per attempt (default 4)")
    p.add_argument("--settle", type=float, default=1.5,
                   help="settle time before measuring (default 1.5)")
    p.add_argument("--rest", type=float, default=2.0,
                   help="idle time between frequency steps (default 2)")
    p.add_argument("--tolerance", type=int, default=100,
                   help="MHz tolerance for 'hit' (default 100)")
    p.add_argument("--nop", default=os.path.join(here, "test-cpu"),
                   help="path to the noop loop binary")
    p.add_argument("--csv", default="vf_sweep.csv", help="output CSV path (default vf_sweep.csv)")
    a = p.parse_args()

    if os.geteuid() != 0:
        sys.exit("run as root (sudo)")
    if not os.path.exists(SMU + "pm_table"):
        sys.exit("ryzen_smu is not loaded (no " + SMU + "pm_table)")
    version = struct.unpack("<I", open(SMU + "pm_table_version", "rb").read(4))[0]
    if version != VERMEER:
        sys.exit(f"PM table 0x{version:08x} not supported (need 0x{VERMEER:08x})")
    if not os.access(a.nop, os.X_OK):
        sys.exit(f"noop binary not found: {a.nop}")

    all_cores = physical_cores()
    if len(all_cores) != N_CORES:
        sys.exit(f"expected {N_CORES} physical cores, found {len(all_cores)}")

    sweep(a, all_cores)


if __name__ == "__main__":
    main()   