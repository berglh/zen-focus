# Zen Focus<!-- omit from toc -->

<img align="right" height="180"  src=./docs/zen-focus-logo.svg />

- [Overview](#overview)
- [What works today](#what-works-today)
- [Requirements](#requirements)
- [Layout](#layout)
- [Build](#build)
- [Licence](#licence)

<br/>

## Overview

A native-feeling hardware monitor for Ryzen CPUs on Linux, built with Rust, GTK4 and libadwaita.
It is meant to read live metrics from the [ryzen_smu](https://github.com/amkillam/ryzen_smu) kernel module,
`k10temp` and other `hwmon` chips, with minimal overhead, similar to HWMonitor in Windows.

**Status: early development.** The application shell is built and runs: sidebar navigation, settings, an About
page, a system tray icon and background mode. The Temperatures pane shows live `k10temp` values (current, min,
mean, max) and `zenf` prints a temperature snapshot. The Processor Info pane shows the CPU's identity, topology, caches and instruction set flags. The Power pane is a placeholder, and
`ryzen_smu` data is not read yet. See [docs/PLAN.md](docs/PLAN.md) for the roadmap and progress.

## What works today

**Monitoring**
- Temperatures pane with one table per detected device (the CPU, from `k10temp`) showing Current, Min, Mean and Max. On a Ryzen 9 5950X that is Tctl, Tccd1 and Tccd2.
- Statistics are collected all the time, whether or not the window is visible. Reset restarts min, max and mean.
- One reader thread per hardware device, so a slow chip cannot delay the others. Sensor files stay open and are read with `pread`.
- `zenf` (CLI, no GTK needed) prints a one-page temperature snapshot.

**Processor info**
- Processor Info pane with the vendor, name, microarchitecture and codename (for example Zen 3, Vermeer), family, model, stepping, microcode and address sizes.
- Topology (sockets, physical cores, logical processors), caches with instance counts and totals, and the frequency limits, boost state and scaling driver.
- Instruction set flags in groups (vector and SIMD, cryptography, virtualisation, security and more): supported ones are highlighted, missing ones are dimmed, and a tooltip describes each.
- Where the values come from: `/proc/cpuinfo` for the identity, flags and topology, and sysfs (`/sys/devices/system/cpu`) for caches, frequencies and boost. The codename is looked up from the AMD family and model. No privileges are needed. The flags are what the kernel reports as usable, not a raw CPUID decode, so a feature the CPU has but that is switched off (for example virtualisation disabled in the BIOS) or that the kernel hides does not appear. Decoding CPUID directly, following AMD's documentation, is planned.

**Intervals and overhead**
- Two separate settings: the sampling interval (how often sensors are read) and the display refresh interval (how often the tables are redrawn). Current, min and max follow every sample, so short spikes are caught even when the display refreshes slowly. The mean is updated once a second.
- Drawing is the main cost, so the Settings page explains that a faster display refresh increases the overhead. Measured on a 5950X (release build, default GTK renderer): sampling at 0.1 s with a 1 s refresh uses about 0.10% of a core with the window open and about 0% while it is hidden in the tray. Redrawing at 0.1 s costs about 0.70%. Memory is about 32 MB PSS whatever the intervals. Details in [docs/PLAN.md](docs/PLAN.md) §10.

**Desktop integration**
- Native GNOME look: libadwaita, follows the system theme and accent colour, with a Follow System / Light / Dark choice in the window menu.
- Sidebar and content layout that collapses on narrow windows.
- Settings stored in GSettings: sampling interval, display refresh interval and run in background. Window size and state are remembered.
- Tray icon (StatusNotifierItem) with Open Zen Focus and Quit. Double-click or middle-click opens the window.
- Run in background (on by default): closing the window hides it and the app keeps running. If no tray host is available, closing quits instead.
- Launching the app again shows the existing window. Ctrl+Q quits.
- Launcher and Activities icon, plus a symbolic tray icon, installed by `make install-dev`.

**Not built yet:** the Power pane, `ryzen_smu` readings, CPU vulnerability status, history and graphs, the footer Start button, `--background` start, and start on login.

The tray needs a StatusNotifier host. Ubuntu enables one by default; stock GNOME needs the AppIndicator extension.

## Requirements

- Linux with GTK 4.22 or newer and libadwaita. Developed and tested on Ubuntu 26.10 (Wayland), targeting Ubuntu 26.04 LTS (GTK 4.22, libadwaita 1.9). The GTK 4.22 requirement is arbitrary: it exists only for the About page logo, so a simpler static logo could allow earlier Ubuntu releases (see `docs/PLAN.md`).
- For `ryzen_smu` data (not read yet; the temperatures come from `k10temp`): the [ryzen_smu](https://github.com/amkillam/ryzen_smu) kernel module, installed with DKMS. Zen Focus only reads its sysfs files and never writes.
- Docker, to build.

## Layout

| Path | Purpose |
|---|---|
| `crates/zenf-core` | GTK-free core (sensors, stats, layouts) |
| `crates/zenf-cli` | `zenf` command line interface, no GTK dependency |
| `crates/zenf-ui` | `zenf-ui` GTK4 + libadwaita application, with its CSS and icons bundled as a GResource |
| `data/` | GSettings schema, desktop file template and app icons |
| `docker/`, `compose.yaml` | Build image and compose service |
| `docs/PLAN.md` | Implementation plan and progress |

## Build

Builds happen in Docker (Ubuntu 26.04); the binaries run on the host.
Docker needs sudo here, so the Makefile uses it by default (`make SUDO= ...` to turn that off).

```sh
make build          # release build into ./target, and compile the GSettings schema
make run            # run zenf-ui on the host (points GSETTINGS_SCHEMA_DIR at data/schemas)
make run-cli        # run zenf on the host
make test           # cargo test
make check          # cargo fmt --check and clippy with warnings as errors
make fmt            # apply rustfmt
make shell          # shell inside the build container
make install-dev    # install the desktop file and icons for the current user
make uninstall-dev  # remove them again
```

The host needs the GTK runtime libraries (`libgtk-4-1`, `libadwaita-1-0`) to run `zenf-ui`.

`make install-dev` is what gives a development build its launcher and Activities icon and its
tray icon. It installs into `~/.local/share` (no sudo) and refreshes the icon cache, which GTK and
the shell otherwise trust even when it is stale.

## Licence

MIT. See [LICENSE](LICENSE).

The six symbolic UI icons in `crates/zenf-ui/resources/icons/scalable/actions/` come from the Yaru icon
theme and are licensed CC-BY-SA-4.0 by their authors. They are bundled so the app looks the same when
the system icon theme changes. See [the icon notice](crates/zenf-ui/resources/icons/NOTICE.md).
