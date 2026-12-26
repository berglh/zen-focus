# Fixes to the ryzen_smu Python scripts

`scripts-vermeer-fixes.patch` fixes `scripts/monitor_cpu.py` and `scripts/test.py` from
[amkillam/ryzen_smu](https://github.com/amkillam/ryzen_smu) so they work on Vermeer (Ryzen 5000), tested on a 5950X
(PM table `0x00380805`, SMU firmware 56.76.0). Out of the box, `monitor_cpu.py` showed impossible values on this CPU.

**Licence:** the patch modifies GPL-2.0 code, so it is licensed under the GNU General Public License version 2, like
`ryzen_smu`, not under Zen Focus's MIT licence. It is kept here as a record and as the basis for an upstream pull
request. No code from it is used in Zen Focus.

**Applies to:** upstream commit `d298366` ("Fix cpuid include on 7.2+ kernels"). From a clone of `ryzen_smu`:

```
git checkout d298366
git apply /path/to/zen-focus/docs/reference/tuning/ryzen_smu/scripts-vermeer-fixes.patch
cd scripts && sudo python3 monitor_cpu.py
```

`monitor_cpu.py` still needs root, because it counts CCDs through `smn`.

## Why the original was wrong on Vermeer

`monitor_cpu.py` reads the PM table with fixed offsets for one table version, `0x240903` (Matisse, Ryzen 3000). On any
other version it asks you to press a key and then reads Matisse offsets anyway. On the 5950X's `0x00380805` that showed
core voltages as frequencies (0.9 to 1.07 "GHz"), core temperatures as activity (40 to 43%), and core power up to
500 W. The C program `userspace/monitor_cpu.c` has the same single layout.

## What the patch fixes

`monitor_cpu.py`
- **Layout by table version.** A small `PM_LAYOUTS` table of per-core offsets, with Matisse (`0x240903`) and Vermeer
  (`0x380805`: power `0x2B0`, frequency `0x430`, activity `0x470`, voltage `0x2F0`). The layout is chosen from
  `pm_table_version`, and the warning only appears for versions that are in neither.
- **Average core voltage** read from the per-core voltage array on Vermeer, instead of Matisse's estimate.
- **The real clock.** On Vermeer `0x430` is the effective clock averaged over sleep, so idle cores read near 0. Each
  core now shows the running clock (effective clock divided by C0 residency) next to the average. Below 5% C0 that
  division gives impossible values (up to 70 GHz was measured), so the running clock is shown as `--` there, and any
  value above the CPU's maximum boost (`cpuinfo_max_freq`) is dropped. Peak frequency uses only valid values.
- **No more "Sleeping".** Every core prints its clock on every refresh; the old sleep test is commented out.
- **Divide by zero.** PPT, TDC and EDC percentages are guarded: the EDC limit reads 0 under some BIOS PBO settings and
  crashed the script.
- **Codename list.** Matches the driver's `smu.h` (it stopped at Pinnacle Ridge, so newer CPUs had no name), and an
  out-of-range codename no longer raises an error.
- **Permission check.** Checks read and write access to the driver's files instead of requiring root by user ID, so
  it also works with suitable file permissions.

`test.py`
- **SMU version check.** The test built only a three-part version string and read exactly 8 characters of the
  `version` file, so the comparison could fail. It now also formats a four-part version when the top byte is set,
  and reads and trims the whole file.
- **Codename list** matches `smu.h`, as above.

## Known issues the patch does not fix

- **SoC voltage** reads 1.0000 V: the script reads the correct value at `0x0B4`, then overwrites it with `0x0B0`.
- **cLDO VDDP and VDDG** read 0: `0x1F4` and `0x1F8` are Matisse offsets, and their Vermeer offsets are not known.
- **EDC "used"** is computed from `0x024` scaled by activity, but on Vermeer that field equals the limit, so the value
  is meaningless.

These and the layout itself are good candidates for an upstream pull request.
