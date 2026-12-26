---
inclusion: always
---
# Product: Zen Focus

An "HWMonitor for Ryzen on Linux": a GTK4 + libadwaita app in Rust with a native Ubuntu/GNOME look. It shows live
metrics from the `ryzen_smu` kernel module, `k10temp` and other `hwmon` chips. It is a rewrite of the Python prototype in
`../zen-focus-py`.

## Hard constraints
- **Minimal overhead.** Reader threads are cheap; drawing is the cost. Nothing is drawn while the window is hidden.
- **Read-only without root.** Never grant user write access to `smn`, `smu_args`, `rsmu_cmd`, `mp1_smu_cmd` or
  `hsmp_smu_cmd`. Writes, and reads that need a mailbox command (Curve Optimizer offsets), go through a polkit helper
  with the GNOME password prompt. Privileged panes load lazily: nothing privileged runs at startup. An optional
  password-free mode is an open decision (`docs/PLAN.md` §7); do not build it before the maintainer decides.
- **Upstream `ryzen_smu` only** (github.com/amkillam/ryzen_smu, via DKMS). Anything we need from the driver goes upstream
  as a PR. No fork is shipped.
- **Unknown PM table versions show "unsupported", never guessed numbers.** Layouts are data keyed by table version.
- **Target:** Ubuntu 26.04 LTS (GTK 4.22, libadwaita 1.9), Wayland first. Only the About logo (`gtk::Svg`) needs GTK 4.22.

## Behaviour decisions
- Current/Min/Mean/Max (Welford) always update, whether or not the window is visible or history is recording.
- Start/Pause controls history and graphs only. Reset clears all statistics and history.
- Run in background is on by default: closing hides to the tray. With no tray host, closing quits.
- The CPU feature flags are what the kernel reports (`/proc/cpuinfo`), not a CPUID decode. A raw CPUID decode is planned;
  do not add `raw-cpuid` or `unsafe` until the maintainer asks.

## Hardware
- Desktop: Ryzen 9 5950X (Vermeer, PM table `0x00380805`). Server: Ryzen 9600X (Granite Ridge, family 0x1A model 0x44),
  whose PM table layout is not decoded yet.

## Status
Phase 0 is done except CI. Phase 1 (UI shell) is mostly done. Phase 2 is in progress: temperatures with colour bands,
separate sampling and display intervals, and the Processor Info pane are built. Next: the SMU reader, the Power pane
(`docs/PLAN.md` §5.6) and the AIO coolant, VRM and fan sensors (§5.7). Later phases, cheapest first: sensor settings and
core ranking (3), history (4), built-in profiling tools without root (5), more sensors (6), privileged Curve Optimizer
and PBO limits (7), advanced tuning (8). The roadmap is in `docs/PLAN.md`; use `#roadmap` to load it.
