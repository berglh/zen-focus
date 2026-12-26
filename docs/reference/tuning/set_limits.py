#!/usr/bin/env python3
"""Set the PPT, TDC and EDC limits at runtime through the SMU, and check that they took effect.

    sudo python3 set_limits.py --show
    sudo python3 set_limits.py --ppt 200 --tdc 135 --edc 180
    sudo python3 set_limits.py --reset

How it works: the value (x1000, so mW or mA) goes into smu_args and the command ID into rsmu_cmd
of the ryzen_smu driver, which sends it to the SMU's RSMU mailbox and stores the response status.
Only three commands are ever sent, the ones ZenStates-Core uses for Zen 2 and Zen 3 (Zen2Settings.cs,
inherited by Zen3Settings.cs): 0x53 SetFastLimit (PPT), 0x54 SetTDCVDDLimit, 0x55 SetEDCVDDLimit.
The result is then checked in the PM table, which reports the active limits (0x000 PPT, 0x008 TDC,
0x020 EDC), without sending anything else.

The change is not stored: a reboot restores the BIOS limits. --reset restores the limits that were
active before the first change in this boot (saved in /run, which is cleared at reboot).

Raising above the BIOS limits: not consistent. Measured on a 5950X (SMU 56.76.0, BIOS 5044): lower
values always took effect and were enforced (TDC 110 A held at 110 A under an all-core load). The
first attempt to raise above the BIOS values (180/120/170 to 200/135/180) was accepted with status OK
but not applied, while later raises worked: PPT 210 W over a 200 W boot value, and TDC 155 A over a
145 A BIOS value, both enforced. The cause of the first failure is not known. Always check the
"PM table reads" line, which the script prints for every limit.

Safety: only Vermeer (PM table 0x380805, codename 12) is accepted, only these three command IDs are
used, the values must be inside the ranges below, and the script stops at the first command the SMU
does not accept. Do not run another SMU tool at the same time: the driver's argument and response
buffers are shared.
"""
import argparse
import json
import os
import struct
import sys
import time

SMU = "/sys/kernel/ryzen_smu_drv/"
STATE = "/run/zenf-smu-limits.json"
VERMEER_TABLE = 0x00380805
VERMEER_CODENAME = 12

# name: (RSMU command, PM table offset of the active limit, unit, lowest, highest)
LIMITS = {
    "ppt": (0x53, 0x000, "W", 45, 300),
    "tdc": (0x54, 0x008, "A", 30, 230),
    "edc": (0x55, 0x020, "A", 30, 230),
}

STATUS = {
    0x01: "OK", 0xFF: "failed", 0xFE: "unknown command", 0xFD: "rejected (prerequisite)",
    0xFC: "rejected (busy)", 0xFB: "command timeout", 0xFA: "invalid argument",
    0xF9: "unsupported", 0xF8: "insufficient size", 0xF7: "mapped error", 0xF6: "PCI failed",
}


def read_bytes(name, size=None):
    with open(SMU + name, "rb") as f:
        return f.read() if size is None else f.read(size)


def write_bytes(name, data):
    with open(SMU + name, "wb", buffering=0) as f:
        written = f.write(data)
    if written != len(data):
        raise OSError(f"short write to {name}: {written} of {len(data)} bytes")


def active_limits():
    table = read_bytes("pm_table")
    return {name: struct.unpack_from("<f", table, offset)[0]
            for name, (_, offset, _, _, _) in LIMITS.items()}


def boot_id():
    with open("/proc/sys/kernel/random/boot_id") as f:
        return f.read().strip()


def load_saved():
    try:
        with open(STATE) as f:
            saved = json.load(f)
        return saved["limits"] if saved.get("boot_id") == boot_id() else None
    except (OSError, ValueError, KeyError):
        return None


def save_original(limits):
    if load_saved() is None:
        with open(STATE, "w") as f:
            json.dump({"boot_id": boot_id(), "limits": limits}, f)


def send(command, value):
    """Send one RSMU command with the value (x1000) as its first argument; return the status"""
    write_bytes("smu_args", struct.pack("<6I", int(round(value * 1000)), 0, 0, 0, 0, 0))
    write_bytes("rsmu_cmd", struct.pack("<I", command))
    return struct.unpack("<I", read_bytes("rsmu_cmd", 4))[0]


def wait_for(name, target, timeout=2.0):
    """Poll the PM table until the limit reads the target, or the timeout passes"""
    end = time.monotonic() + timeout
    while True:
        value = active_limits()[name]
        if abs(value - target) < 0.5 or time.monotonic() > end:
            return value
        time.sleep(0.05)


def show(title, limits):
    print(title + "  " + "  ".join(f"{n.upper()} {limits[n]:.0f} {LIMITS[n][2]}" for n in LIMITS))


def checks(need_root):
    if need_root and os.geteuid() != 0:
        sys.exit("run as root (sudo): sending SMU commands needs write access to rsmu_cmd")
    if not os.path.exists(SMU + "rsmu_cmd"):
        sys.exit("ryzen_smu is not loaded, or this CPU has no RSMU mailbox")
    version = struct.unpack("<I", read_bytes("pm_table_version", 4))[0]
    codename = int(read_bytes("codename").decode().strip() or 0)
    if version != VERMEER_TABLE or codename != VERMEER_CODENAME:
        sys.exit(f"only Vermeer is supported (PM table 0x{version:08x}, codename {codename}); "
                 f"the command IDs differ on other CPUs")
    return read_bytes("version").decode().strip()


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name, (_, _, unit, low, high) in LIMITS.items():
        p.add_argument(f"--{name}", type=float, help=f"{name.upper()} limit in {unit} ({low} to {high})")
    p.add_argument("--reset", action="store_true",
                   help="restore the limits that were active before the first change in this boot")
    p.add_argument("--show", action="store_true", help="only show the active limits")
    a = p.parse_args()

    firmware = checks(need_root=not a.show)
    before = active_limits()
    print(f"SMU firmware {firmware}")
    show("active:  ", before)
    if a.show:
        saved = load_saved()
        if saved:
            show("at boot: ", saved)
        return

    if a.reset:
        targets = load_saved()
        if targets is None:
            sys.exit("nothing to reset: no change was made in this boot")
    else:
        targets = {n: getattr(a, n) for n in LIMITS if getattr(a, n) is not None}
        if not targets:
            p.error("give at least one of --ppt, --tdc, --edc, or use --reset or --show")
        for name, value in targets.items():
            _, _, unit, low, high = LIMITS[name]
            if not low <= value <= high:
                sys.exit(f"{name.upper()} {value:g} {unit} is outside {low} to {high} {unit}")

    save_original(before)

    failed = False
    for name, value in targets.items():
        command, _, unit, _, _ = LIMITS[name]
        status = send(command, value)
        label = STATUS.get(status, f"0x{status:02X}")
        if status != 0x01:
            print(f"{name.upper()}: the SMU did not accept command 0x{command:02X} ({label}); stopping")
            failed = True
            break
        now = wait_for(name, value)
        result = "active" if abs(now - value) < 0.5 else "NOT reflected in the PM table"
        print(f"{name.upper()}: sent {value:g} {unit} (status {label}), PM table reads {now:.1f} {unit}: {result}")
        failed |= result != "active"

    show("now:     ", active_limits())
    if failed:
        print("Not every limit took effect. Values above the BIOS limits were not always applied; if"
              " so, raise the BIOS limits and lower them here. --reset restores the limits from before"
              " the first change; a reboot restores the BIOS limits.")
        sys.exit(1)


if __name__ == "__main__":
    main()
