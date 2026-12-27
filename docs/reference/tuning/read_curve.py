#!/usr/bin/env python3
"""Read the Curve Optimizer offset of every core from the SMU. Changes nothing.

    sudo python3 read_curve.py

Sends one command per core: MP1 0x48 (get the DLDO PSM margin), with the core mask
(ccd << 28) | ((core % 8) << 20) in the first argument. The answer is a signed number.
Verified on a 5950X (Vermeer) only, so anything else is refused. Do not run another SMU
tool at the same time: the driver's argument buffer is shared.
"""
import os
import struct
import sys

SMU = "/sys/kernel/ryzen_smu_drv/"
VERMEER_TABLE = 0x00380805
VERMEER_CODENAME = 12
GET_MARGIN = 0x48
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
        margin = struct.unpack("<i", read("smu_args")[:4])[0]
        print(f"core {core:2d}: {margin:+d}")


if __name__ == "__main__":
    main()
