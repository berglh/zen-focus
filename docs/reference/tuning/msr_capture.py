#!/usr/bin/env python3
"""Zen Focus: read the P-state MSRs, then capture APERF/MPERF/TSC next to the PM table.

Needs root (it reads /dev/cpu/N/msr). It only reads: no MSR, SMU or sysfs file is written.
Run:   sudo python3 /tmp/zenf-c0/msr_capture.py
Takes about 90 seconds. Close busy programs first. Output goes to /tmp/zenf-msr/ and is
handed back to the user who ran sudo:
  pstates.txt   P-state definitions decoded from the MSRs
  windows.csv   one row per core per 100 ms window
Phase 2 starts a small busy loop pinned to core 3 (logical CPU 3) with a duty cycle.
"""
import csv
import os
import struct
import subprocess
import sys
import time

if os.geteuid() != 0:
    sys.exit("This script reads MSRs and must run as root: sudo python3 " + sys.argv[0])

OUT = "/tmp/zenf-msr"
PM = "/sys/kernel/ryzen_smu_drv/pm_table"
PM_SIZE = 2288
CORES = 16
SIBLING_OFFSET = 16        # logical CPU i and i+16 are the two threads of core i (5950X)
TARGET = 3                 # the core that gets the duty-cycle load
READER_CPU = 10            # this script runs here
WINDOW = 0.1               # seconds

MSR_TSC = 0x10
MSR_MPERF = 0xE7
MSR_APERF = 0xE8
MSR_HWCR = 0xC0010015
MSR_PSTATE_CURLIM = 0xC0010061
MSR_PSTATE_CTL = 0xC0010062
MSR_PSTATE_STAT = 0xC0010063
MSR_PSTATE_DEF = 0xC0010064   # P0; eight consecutive registers

os.makedirs(OUT, exist_ok=True)
_fds = {}


def msr(cpu, reg):
    if cpu not in _fds:
        _fds[cpu] = os.open(f"/dev/cpu/{cpu}/msr", os.O_RDONLY)
    return int.from_bytes(os.pread(_fds[cpu], 8, reg), "little")


def idle_times(cpu):
    """Cumulative microseconds in each cpuidle state of a logical CPU"""
    out = []
    for state in range(3):
        try:
            with open(f"/sys/devices/system/cpu/cpu{cpu}/cpuidle/state{state}/time") as fh:
                out.append(int(fh.read()))
        except OSError:
            out.append(-1)
    return out


# ---- Part 1: P-state definitions --------------------------------------------------------
lines = []
for cpu in (0, TARGET):
    lines.append(f"== logical CPU {cpu} ==")
    hwcr = msr(cpu, MSR_HWCR)
    lines.append(f"HWCR           {hwcr:#018x}  CpbDis (bit 25, 1 = boost off): {(hwcr >> 25) & 1}")
    lim = msr(cpu, MSR_PSTATE_CURLIM)
    lines.append(f"PStateCurLim   {lim:#018x}  CurPstateLimit {lim & 7}, PstateMaxVal {(lim >> 4) & 7}")
    lines.append(f"PStateCtl      {msr(cpu, MSR_PSTATE_CTL):#018x}")
    lines.append(f"PStateStat     {msr(cpu, MSR_PSTATE_STAT):#018x}  current P-state {msr(cpu, MSR_PSTATE_STAT) & 7}")
    for n in range(8):
        v = msr(cpu, MSR_PSTATE_DEF + n)
        enabled = v >> 63
        fid = v & 0xFF
        did = (v >> 8) & 0x3F
        vid = (v >> 14) & 0xFF
        # CoreCOF = FID / DID * 200 MHz (AMD PPR, family 17h and later). Check it against the
        # nominal clock below: P0 should be about 3400 MHz on a 5950X.
        mhz = fid / did * 200 if did else 0.0
        lines.append(
            f"P{n} def {v:#018x}  enabled {enabled}  FID {fid:#04x} ({fid})  DID {did:#04x} ({did})"
            f"  VID {vid:#04x}  ->  {mhz:7.1f} MHz"
        )
lines.append("")
lines.append("Reference from sysfs: acpi_cppc nominal_freq 3401 MHz, lowest_freq 550 MHz.")
text = "\n".join(lines)
print(text)
with open(f"{OUT}/pstates.txt", "w") as fh:
    fh.write(text + "\n")

# ---- Part 2: APERF / MPERF / TSC next to the PM table -----------------------------------
os.sched_setaffinity(0, {READER_CPU})
pm_fd = os.open(PM, os.O_RDONLY)

LOAD = r'''
import os, sys, time
os.sched_setaffinity(0, {%d})
duty, dur = float(sys.argv[1]), float(sys.argv[2])
period = 0.1
busy = duty * period
end = time.perf_counter() + dur
while time.perf_counter() < end:
    t = time.perf_counter()
    while time.perf_counter() - t < busy:
        pass
    rest = period - busy
    if rest > 0:
        time.sleep(rest)
''' % TARGET


def counters():
    """TSC, MPERF, APERF and cpuidle times of both threads of every core"""
    snap = []
    for core in range(CORES):
        row = []
        for cpu in (core, core + SIBLING_OFFSET):
            row.append((msr(cpu, MSR_TSC), msr(cpu, MSR_MPERF), msr(cpu, MSR_APERF), idle_times(cpu)))
        snap.append(row)
    return snap


def pm_row(table, core):
    f = lambda off: struct.unpack_from("<f", table, off + 4 * core)[0]
    return f(0x3F0) * 1000.0, f(0x430) * 1000.0, f(0x470), f(0x4B0), f(0x4F0)


csv_file = open(f"{OUT}/windows.csv", "w", newline="")
w = csv.writer(csv_file)
w.writerow(
    ["phase", "core", "wall_s"]
    + [f"t{t}_{k}" for t in (0, 1) for k in ("tsc", "mperf", "aperf", "poll_us", "c1_us", "c2_us")]
    + ["pm_requested_mhz", "pm_effective_mhz", "pm_c0", "pm_c1", "pm_c6"]
)


def capture(phase, seconds):
    previous = counters()
    t_prev = time.perf_counter()
    end = t_prev + seconds
    while time.perf_counter() < end:
        time.sleep(WINDOW)
        current = counters()
        table = os.pread(pm_fd, PM_SIZE, 0)
        t_now = time.perf_counter()
        for core in range(CORES):
            if core == READER_CPU:
                continue
            fields = []
            for thread in (0, 1):
                a, b = previous[core][thread], current[core][thread]
                fields += [b[0] - a[0], b[1] - a[1], b[2] - a[2]] + [y - x for x, y in zip(a[3], b[3])]
            w.writerow([phase, core, round(t_now - t_prev, 6)] + fields + list(pm_row(table, core)))
        previous, t_prev = current, t_now


print("\nphase: idle, 20 s", flush=True)
capture("idle", 20)
for duty in (0.01, 0.05, 0.10, 0.25, 0.50, 1.0):
    label = f"duty{duty * 100:g}"
    print(f"phase: {label}% on core {TARGET}, 10 s", flush=True)
    child = subprocess.Popen([sys.executable, "-c", LOAD, str(duty), "11"])
    time.sleep(1.0)
    capture(label, 10)
    child.wait()
    time.sleep(1.0)
csv_file.close()

# Hand the files back to the user who ran sudo
uid, gid = os.environ.get("SUDO_UID"), os.environ.get("SUDO_GID")
if uid and gid:
    for path in (OUT, f"{OUT}/pstates.txt", f"{OUT}/windows.csv"):
        os.chown(path, int(uid), int(gid))
print(f"\nDone. Files are in {OUT}/ (pstates.txt, windows.csv).")
