---
inclusion: auto
name: performance
description: How to profile Zen Focus CPU, memory and wakeups, and the baseline numbers to compare against. Use when measuring overhead or changing sampling, drawing or threading.
---
# Measuring performance

## Method (as in `docs/PLAN.md` §10)
- Run the release binary with an isolated settings backend (`GSETTINGS_BACKEND=keyfile` and a temporary
  `XDG_CONFIG_HOME`), so the maintainer's dconf values are not touched.
- Wait 5 s, then read per-thread CPU ticks and context switches from `/proc/<pid>/task/*/stat` and `status` over a 20 s
  window, or 60 s for small numbers. Ticks are 10 ms, so state the resolution.
- Judge memory by PSS and private (anonymous) memory from `smaps_rollup`, not RSS.
- Idle CPU and wakeups are noisy at this scale. Trust memory and thread counts, and say a run is a single sample.
- The hidden-window case needs the maintainer to close the window by hand.

## Baseline (5950X, default renderer, Temperatures pane)
| Sampling / refresh | Window | CPU | Wakeups/s | PSS |
|---|---|---|---|---|
| 0.1 s / 0.1 s | visible | 0.70% | 53.8 | 32.3 MB |
| 0.1 s / 1.0 s | visible | 0.10% | 16.5 | 32.3 MB |
| 0.1 s / 1.0 s | hidden | about 0.00% | 12.3 | 32.4 MB |
| 0.1 s / 5.0 s | visible | 0.05% | 13.0 | 32.3 MB |

- Each redraw costs about 0.7 ms of CPU on the GTK main thread. The `k10temp` reader is under 0.005% of a core at
  0.1 s.
- The ksni `blocking-1` thread wakes twice a second even when idle.
- Keep GTK's default renderer. Avoid `ngl`, which used the most memory.
