# Tuning reference scripts

Prototypes from tuning a Ryzen 9 5950X (Vermeer, PM table `0x00380805`, SMU firmware 56.76.0) on an ASUS ROG STRIX
X570-I GAMING with BIOS 5044, on 2026-12-25. They are kept as the reference design for Zen Focus's profiling,
benchmark and tuning features (`docs/PLAN.md` §9, Phases 5, 7 and 8). They are not part of the build and are not
maintained as tools. The results are written up in [5950X-X570I-tuning.md](5950X-X570I-tuning.md).

## The scripts

| File | Root | What it does | Becomes |
|---|---|---|---|
| `core_boost.py` | no | Single-core profile (a `nop` loop pinned to each core) and an all-core stress-ng run. Samples the SMU PM table, the kernel's clock and hwmon sensors at 10 Hz and writes CSV files. | Core profiler and all-core benchmark (Phase 5) |
| `set_limits.py` | yes | Sets PPT, TDC and EDC at runtime through SMU commands and verifies each one in the PM table. `--reset` restores the values from before the first change. | Editable PBO limits (Phase 7) |
| `sweep_ppt.sh` | yes | Steps one limit (`LIMIT=ppt`, `tdc` or `edc`) and runs the all-core test at each step, waiting for the coolant to cool between runs. | Auto-sweep of PBO limits (Phase 8) |
| `final_bench.sh` | yes | Sets the chosen limits, then runs the full test twice and the mix test once, each from the same coolant temperature. | Saved runs and comparisons (Phase 5) |
| `ryzen_smu/scripts-vermeer-fixes.patch` | | Fixes to `ryzen_smu`'s `monitor_cpu.py` and `test.py` for Vermeer (GPL-2.0, see its README). | Upstream pull request |
| `nop.c` | | The single-core load: an endless `nop` loop. Build with `gcc -O0 -o test-cpu nop.c`. | Built-in load (Phase 5) |

Root-only scripts refuse to run without it. Everything they read (PM table, cpufreq, hwmon) is readable without
root with the `ryzen_smu` file-mode change described in `docs/PLAN.md` §7.1; only SMU commands need root.

## Ideas worth carrying into Zen Focus

**Work per MHz.** stress-ng's bogo-ops per second divided by the all-core clock. It stays constant (5.04 on the
5950X) while the clock and the work rise together. When it drops, the CPU is throttling instructions and the clock
reading overstates performance: at EDC 100 A the clock rose 145 MHz while work fell 7% and work per MHz fell to 4.53.
Any feature that ranks settings must show work done, not only clocks.

**MHz per watt.** The clock gained per extra watt of package power between two steps. It finds the knee of the power
curve without guessing: on the 5950X it was about 7 MHz/W below 170 W and under 2 MHz/W above 180 W, so 180 W was the
last step worth its heat.

**Coolant gating.** Before each run, wait until the AIO coolant (hwmon `kraken2`, label `Coolant`) falls to a start
temperature (38.5 °C here, with a 10 minute timeout). A warmer loop means more leakage and lower clocks at the same
power, so without this the run order shows up in the results. With it, repeat all-core runs agreed within 10 MHz. A
CPU temperature can serve the same purpose where there is no coolant sensor, but it recovers faster than the loop,
so it is the weaker check.

**Noise first.** Run the same settings twice before comparing anything. Repeats agreed within about 6 MHz per core
single-core and under 10 MHz all-core, so only differences of 20 MHz or more were treated as real.

**Which limit holds.** For PPT and TDC, the share of samples at 98% of the limit or more. A limit held 100% of the
time is the one to raise; none held means voltage is the limit. EDC cannot be judged this way.

**Read back every write.** The PM table shows the live limits, so every SMU write is checked against it. Lowering a
limit was always enforced; raising one above the BIOS value was once accepted with status OK but not applied.

## PM table facts the scripts rely on (Vermeer `0x00380805`)

| Offset | Value | Note |
|---|---|---|
| `0x000` / `0x004` | PPT limit / package power (W) | |
| `0x008` / `0x00C` | TDC limit / current (A) | |
| `0x010` / `0x014` | Thermal limit / temperature (°C) | |
| `0x020` / `0x024` | EDC limit / "used" (A) | the second field always equals the limit |
| `0x02C` | Package core voltage (V) | about 0.17 V above the core voltage under load |
| `0x060`, `0x064` | Core power, SoC power (W) | |
| `0x0C0`, `0x128`, `0x138` | FCLK, UCLK, MCLK (MHz) | |
| `0x2B0` + 4·i | Core power (W) | slot `i` is `core_id` `i` |
| `0x2F0` + 4·i | Core voltage (V) | |
| `0x330` + 4·i | Core temperature (°C) | |
| `0x3F0` + 4·i | Requested clock (GHz) | not the real clock |
| `0x430` + 4·i | Effective clock (GHz) | matches the kernel's `cpuinfo_avg_freq` |
| `0x470` + 4·i | C0 residency (%) | |

Each value covers about 1 ms, so a single read is a snapshot, not an average. Other table versions put these at other
offsets; the scripts refuse anything but `0x00380805`.

## SMU commands used (verified on this CPU and firmware only)

| Purpose | Mailbox and ID | Argument |
|---|---|---|
| Set PPT / TDC / EDC | RSMU `0x53` / `0x54` / `0x55` | value × 1000 |
| Read a Curve Optimizer offset | MP1 `0x48` | `(ccd << 28) \| ((core % 8) << 20)`, signed result |

The limit IDs come from [ZenStates-Core](https://github.com/irusanov/ZenStates-Core) (`Zen2Settings.cs`); the
Curve Optimizer read was tested with [ruv.py](https://github.com/svenlange2/Ryzen-5800x3d-linux-undervolting).
Command IDs differ between generations, and an unknown ID can freeze the SMU until a reboot.

## Not included

- `monitor_cpu.py` from `ryzen_smu` itself: it is GPL. The fixes that make it work on Vermeer are kept as a patch in
  [ryzen_smu/](ryzen_smu/README.md), licensed GPL-2.0 like the code it modifies, with what each fix does and what is
  still broken.
- `ruv.py`: a third-party script; use the link above.
- The CSV results: the numbers that matter are in the write-up.

## Caveats

- Vermeer only, and measured on one chip. Offsets, IDs and the numbers above will not transfer to other CPUs.
- The all-core load is stress-ng; Zen Focus's own load must be checked against it before results are compared.
- The sensor names (`kraken2`, `asusec`) are this machine's. Zen Focus matches sensors generically (§5.7).
