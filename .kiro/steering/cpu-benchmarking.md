---
inclusion: auto
name: cpu-benchmarking
description: Method for measuring CPU boost, PBO limits and Curve Optimizer settings, and for building Zen Focus's profiling and benchmark features. Use when running or analysing CPU benchmarks, or working on the core profiler, all-core benchmark or limit sweeps.
---
# CPU benchmarking method

Learned while tuning the 5950X on 2026-12-25. The scripts, their README and the write-up are in
`docs/reference/tuning/`.

## Rules
- **Change one setting at a time.** Several BIOS changes at once made an earlier run impossible to interpret.
- **Measure the noise first.** Run the same settings twice. On the 5950X repeats agree within about 6 MHz per core
  single-core and under 10 MHz all-core; smaller differences are not findings.
- **Start every run from the same coolant temperature** (wait for the AIO coolant to fall to about 38.5 °C) and
  discard the first 5 s of an all-core run.
- **Report work done next to clocks** (stress-ng bogo-ops/s, and work per MHz). A clock can rise while work falls.
- **Find which limit holds.** Report each of PPT and TDC against its limit with the share of time at the limit. EDC
  cannot be judged this way (its field reports the limit).
- **Close busy programs first** (Syncthing rescans, browsers, Kiro): background load lowers boost.

## Tests
- **Single-core:** a `nop` loop pinned with `taskset` to one core at a time, 1.5 s settle, 6 s of samples at 0.1 s,
  3 s rest between cores. Record SMU effective and requested clocks, voltage, power and temperature, and the kernel's
  `cpuinfo_avg_freq`. Use means: the kernel's single samples are noisy, so its max overstates.
- **All-core:** `stress-ng --cpu 0 --cpu-method matrixprod --verify --metrics-brief` for 60 s (compute). The mix mode
  (`--cache`, `--stream`, `--memcpy`) runs hotter and shows the worst-case temperatures.

## What the 5950X showed
- Boost is limited by voltage per core; the +200 MHz override does nothing until Curve Optimizer lowers the voltage.
- All-core: TDC was the stock limit; with higher limits the curve becomes the limit at about 186 W.
- PPT knee about 170 to 180 W (7 MHz per W below 170 W, under 2 MHz per W above 180 W).
- Lower EDC raised all-core work down to about 110 A; at 100 A instructions were throttled (work −7%).
- Faster memory costs SoC power (+11 W at DDR4-3733), which comes out of the PPT budget.
