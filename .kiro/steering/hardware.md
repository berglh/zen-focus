---
inclusion: fileMatch
fileMatchPattern: ["crates/zenf-core/**", "crates/zenf-cli/**"]
---
# Hardware data sources

## hwmon
- hwmon numbering changes between boots: find chips by their `name` file.
- `k10temp` on the 5950X exposes only Tctl, Tccd1 and Tccd2, with no `temp*_max` or `temp*_crit`.
- Read latency varies a lot: `k10temp` about 2 µs, nvme about 290 µs, jc42 about 1 ms, nct6798 up to 357 µs. That is
  why there is one reader thread per device.
- Attributes cannot be polled or watched with inotify, so polling is the only option.

## ryzen_smu (`/sys/kernel/ryzen_smu_drv`)
- Reads need no root with the maintainer's driver mode change. The files needed are `pm_table`,
  `pm_table_version` (4 bytes, little-endian), `pm_table_size`, `version`, `codename` and `drv_version`.
- Each `pm_table` read makes the driver refresh the table over the SMU. Keep polling at 100 ms or slower.
- `smn` needs a write before a read; do not use it. Get the CCD count from `k10temp` or CPUID instead.
- Vermeer (`0x00380805`, 2288 bytes): the thermal limit is at offset `0x010` (90.0 °C on the 5950X). The full offset
  table and the 2026-12-25 findings are in `docs/PLAN.md` §3. Values are little-endian `f32`; reject implausible values.
- SoC and fabric (Vermeer): power `0x064`, SoC target `0x0B0`, measured `0x0B4`, FCLK `0x0C0`, UCLK `0x0C8`, MEMCLK `0x0CC`,
  VDDM `0x220`, VDDP `0x224`, VDDG IOD `0x228`, VDDG CCD `0x22C`. VDDM, UCLK and MEMCLK are not independently verified.
  There is no DRAM or VDD IO voltage in the table.
- Per-core C-state residency (%): C0 `0x470`, CC1 `0x4B0`, CC6 `0x4F0`; the three sum to 100. The kernel's `cpuidle`
  counts what Linux asked for, which differs from what the hardware did.
- Per-core slot `i` is `core_id` `i`. `0x430` is the effective clock (matches the kernel's `cpuinfo_avg_freq`, near 0
  when idle); `0x3F0` is the requested clock, not the real one. Do not label `0x3F0` as "frequency".
- Each value covers about 1 ms. A reader that samples once per interval shows noise at idle; average several reads.
- The EDC field (`0x024`) is the limit most of the time, so it is not a measured current (it read 120.0 against a 120 A limit at idle). The app shows an estimate that matches `monitor_cpu.py` in `ryzen_smu`: field × average C0 residency of the physical cores (`0x470`, 16 slots), not below the TDC. Label it an estimate.
- A higher clock is not more work: at a low EDC the CPU throttles instructions while the clock rises. Anything that
  ranks settings must report work done, not only clocks.
- The live PPT/TDC/EDC limits are in the table (`0x000`, `0x008`, `0x020`), so it is the read-back for limit writes.
- Derive layouts from our own idle/load dumps. Other projects' offset tables are reference only (licensing).

## Board sensors (hwmon)
- Match by chip name and label, case-insensitive, never by board. A label containing "coolant" is an AIO; show its chip's
  pump and fan speeds with it. `asusec` has the VRM and chipset temperatures and fans (labels containing
  `VRM` or `Chipset`); it stays on the sampling interval despite its fans. `nct67xx` has the system fans.
- Some sensors return an error on read (asusec `temp2`: ENODATA). Skip them at discovery. Hide fans that read 0 RPM.

## Privileged SMU commands (5950X, SMU 56.76.0; Phase 7 only, through `zenf-helper`)
- PBO (RSMU): PPT/TDC/EDC `0x53`/`0x54`/`0x55` (x1000), thermal limit `0x56` (MP1 `0x3E` fallback), scalar set `0x58`
  (x100, 0 = auto, unverified) and get `0x6C` (float), boost limit get `0x6E` (MHz).
- Curve Optimizer write (one core): MP1 `0x35`, argument 0 = core mask | (offset & 0xffff), -30 to +30. Vermeer only: on
  Zen 2 the same ID sets all cores. Lasts until reboot; whether it survives suspend is untested.
- Curve Optimizer read: MP1 `0x48`, argument 0 = `(ccd << 28) | ((core % 8) << 20)`, signed result.
- PPT/TDC/EDC writes: RSMU `0x53` / `0x54` / `0x55`, value × 1000. Lowering is enforced; raising above the BIOS value was
  not always applied. Always read the limit back from the PM table.
- IDs differ by generation and unknown IDs can freeze the SMU. Never send an ID that is not verified for the codename.

## CPU information
`cpuinfo/` reads `/proc/cpuinfo` and `/sys/devices/system/cpu` (caches, cpufreq, boost). The codename comes from the AMD
family and model table in `architecture.rs`; an unknown model gets no codename row.

## 1-Wire air sensor (development aid)

- A DS18B20 (family `0x28`) on a passive serial adapter (Prolific `067b:2303`), off by default (`air-sensor` setting).
  One sensor on the bus; the app never probes serial ports on its own.
- The user gets access with a udev `uaccess` rule (`/etc/udev/rules.d/70-zenf-1wire.rules`), not the `dialout` group.
- The port is locked with `flock`, as `pydigitemp` does. A reading takes about 0.8 s and is taken at most every 5 s.
