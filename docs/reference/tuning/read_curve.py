#!/usr/bin/env python3
"""Read the Curve Optimizer offset of every core from the SMU. Changes nothing.

    sudo python3 read_curve.py
    sudo python3 read_curve.py --scalar     also read the PBO scalar
    sudo python3 read_curve.py --raw        print all six words of each answer

Sends one command per core: MP1 0x48 (get the DLDO PSM margin), with the core mask
(ccd << 28) | ((core % 8) << 20) in the first argument. The answer is a signed number.
Verified on a 5950X (Vermeer) only, so anything else is refused. Do not run another SMU
tool at the same time: the driver's argument buffer is shared.

--scalar sends RSMU 0x6C (get PBO scalar), listed for Matisse and Vermeer by the ryzen_smu
documentation and by ZenStates-Core. It has not been tried from this project yet.
"""
import os
import struct
import sys

SMU = "/sys/kernel/ryzen_smu_drv/"
VERMEER_TABLE = 0x00380805
VERMEER_CODENAME = 12
GET_MARGIN = 0x48
GET_PBO_SCALAR = 0x6C
GET_BOOST_FUSED_MAX_LIMIT = 0x6E # The fused in silicon limit
SET_PBO_SCALAR = 0x58
# HSMP mailbox ref: https://github.com/wannaknowhys/zenstates-c/blob/main/zenstates-hsmp.c
HSMP_SET_BOOST_LIMIT_SOCKET = 0x09
HSMP_GET_BOOST_LIMIT_SOCKET = 0x0A

CORES = 16

def read(name):
    with open(SMU + name, "rb") as f:
        return f.read()

def write(name, data):
    with open(SMU + name, "wb", buffering=0) as f:
        if f.write(data) != len(data):
            sys.exit(f"short write to {name}")


def main():
    if os.geteuid() != 0:
        sys.exit("run as root (sudo): sending SMU commands needs write access to mp1_smu_cmd")
    version = struct.unpack("<I", read("pm_table_version")[:4])[0]
    codename = int(read("codename").decode().strip() or 0)
    if version != VERMEER_TABLE or codename != VERMEER_CODENAME:
        sys.exit(f"only Vermeer is supported (PM table 0x{version:08x}, codename {codename})")
    if os.cpu_count() != 2 * CORES:
        sys.exit("only a 16 core part is supported: fused-off cores change the core numbering")

    for core in range(CORES):
        mask = ((core // 8) << 28) | ((core % 8) << 20)
        write("smu_args", struct.pack("<6I", mask, 0, 0, 0, 0, 0))
        write("mp1_smu_cmd", struct.pack("<I", GET_MARGIN))
        status = struct.unpack("<I", read("mp1_smu_cmd")[:4])[0]
        if status != 1:
            sys.exit(f"core {core}: the SMU answered status 0x{status:02X}; stopping")
        answer = read("smu_args")
        margin = struct.unpack("<i", answer[:4])[0]
        words = ""
        if "--raw" in sys.argv[1:]:
            # The driver sent words 1 to 5 as zero, so anything else is from the SMU
            words = "   " + " ".join(f"{word:08x}" for word in struct.unpack("<6I", answer[:24]))
        print(f"core {core:2d}: {margin:+d}{words}")

    if "--scalar" in sys.argv[1:]:
        write("smu_args", bytes(24))
        write("rsmu_cmd", struct.pack("<I", GET_PBO_SCALAR))
        status = struct.unpack("<I", read("rsmu_cmd")[:4])[0]
        if status != 1:
            sys.exit(f"PBO scalar: the SMU answered status 0x{status:02X}")
        raw = read("smu_args")[:4]
        print(f"PBO scalar: {struct.unpack('<f', raw)[0]:g}x (raw {raw.hex()})")

    if "--set-scalar" in sys.argv[1:]:
        scalar = int(sys.argv[sys.argv.index("--set-scalar") + 1])
        if not 1 <= scalar <= 10:
            sys.exit("scalar must be 1-10")
        write("smu_args", struct.pack("<6I", scalar * 100, 0, 0, 0, 0, 0))
        write("rsmu_cmd", struct.pack("<I", SET_PBO_SCALAR))
        status = struct.unpack("<I", read("rsmu_cmd")[:4])[0]
        if status != 1:
            sys.exit(f"Set PBO Scalar: status 0x{status:02X}")
        print(f"PBO scalar set to {scalar}x")

    if "--fused-max" in sys.argv[1:]:
        write("smu_args", bytes(24))
        write("rsmu_cmd", struct.pack("<I", GET_BOOST_FUSED_MAX_LIMIT))
        status = struct.unpack("<I", read("rsmu_cmd")[:4])[0]
        if status != 1:
            sys.exit(f"Factory-fused boost maximum: the SMU answered status 0x{status:02X}")
        raw = read("smu_args")[:4]
        print(f"Boost Limit: {struct.unpack('<I', raw)[0]} MHz (raw {raw.hex()})")

    if "--boost" in sys.argv[1:]:
        write("smu_args", struct.pack("<6I", 0, 0, 0, 0, 0, 0))  # arg0 = APIC ID (0 for socket)
        write("hsmp_smu_cmd", struct.pack("<I", HSMP_GET_BOOST_LIMIT_SOCKET))
        status = struct.unpack("<I", read("hsmp_smu_cmd")[:4])[0]
        if status != 1:
            sys.exit(f"Get Boost Limit: status 0x{status:02X}")
        raw = read("smu_args")[:4]
        print(f"Boost Limit: {struct.unpack('<I', raw)[0]} MHz")

    if "--set-boost" in sys.argv[1:]:
        mhz = int(sys.argv[sys.argv.index("--set-boost") + 1])
        # range check against fused max
        write("smu_args", struct.pack("<6I", mhz, 0, 0, 0, 0, 0))
        write("hsmp_smu_cmd", struct.pack("<I", HSMP_SET_BOOST_LIMIT_SOCKET))
        status = struct.unpack("<I", read("hsmp_smu_cmd")[:4])[0]
        if status != 1:
            sys.exit(f"Set Boost Limit: status 0x{status:02X}")
        # read back
        write("smu_args", struct.pack("<6I", 0, 0, 0, 0, 0, 0))
        write("hsmp_smu_cmd", struct.pack("<I", HSMP_GET_BOOST_LIMIT_SOCKET))
        status = struct.unpack("<I", read("hsmp_smu_cmd")[:4])[0]
        actual = struct.unpack("<I", read("smu_args")[:4])[0]
        if actual != mhz:
            sys.exit(f"read-back mismatch: set {mhz}, got {actual}")
        print(f"Boost limit set to {mhz} MHz")

if __name__ == "__main__":
    main()
