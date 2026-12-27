# Zen Focus<!-- omit from toc -->

<img align="right" height="180"  src=./docs/zen-focus-logo.svg />

- [Overview](#overview)
- [What works today](#what-works-today)
- [Settings](#settings)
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
- Native GNOME look: libadwaita, follows the system theme and accent colour, with a Follow System / Light / Dark choice under Settings > Appearance.
- Sidebar and content layout that collapses on narrow windows.
- Settings stored in GSettings: sampling interval, display refresh interval and run in background. Window size and state are remembered.
- Tray icon (StatusNotifierItem) with Open Zen Focus and Quit. Double-click or middle-click opens the window.
- Run in background (on by default): closing the window hides it and the app keeps running. If no tray host is available, closing quits instead.
- Launching the app again shows the existing window. Ctrl+Q quits.
- Launcher and Activities icon, plus a symbolic tray icon, installed by `make install-dev`.

**Not built yet:** the Power pane, `ryzen_smu` readings, CPU vulnerability status, history and graphs, the footer Start button, `--background` start, and start on login.

The tray needs a StatusNotifier host. Ubuntu enables one by default; stock GNOME needs the AppIndicator extension.

## Settings

The Settings pane keeps each description to one short line. The details are here.

| Setting | What it does |
|---|---|
| Appearance | Follow System, Light or Dark. Opens a list to choose from. |
| Sampling interval | How often the sensors are read (0.1 to 10 s). Current, min and max follow every sample, so short spikes are caught. The mean is updated at most once a second. Reading is cheap: under 0.005% of a core at 0.1 s. |
| Fan and pump polling interval | How often a chip with fan or pump speeds is read (1 to 30 s, default 5 s). It applies to the whole chip, so the coolant temperature of an AIO follows it. The VRM and chipset sensors of `asusec` are cheap to read and follow the sampling interval. On the ASUS X570-I the `nct6798` driver re-reads the whole chip for about 69 ms of CPU per refresh, which is about 3.4% of a core at 1 or 2 s, 1.4% at 5 s and 0.7% at 10 s (measured). Other tools such as psensor pay the same. |
| Display refresh interval | How often the tables are redrawn (0.1 to 10 s). Drawing is the main cost of the app: about 0.7 ms of CPU per redraw, roughly 0.1% of a core at 1 s and 0.8% at 0.1 s. Nothing is drawn while the window is hidden. |
| Run in background | Closing the window hides it and the app keeps running in the system tray. Without a tray host, closing quits. |
| Colour temperatures | Colours each temperature by how close it is to the thermal limit: yellow within 20 °C, orange within 10 °C, red within 5 °C. Values below the cool threshold are light blue. |
| Cool below | The temperature under which values are light blue (default 45 °C). |
| CPU thermal limit | 0 reads the limit from the CPU. A chip's own `tempN_crit` is used when it has one. For the CPU, `k10temp` has none, so the limit comes from the `ryzen_smu` PM table, for the table versions this app knows (Vermeer, 90 °C on a 5950X). Set a value here to use your own, for example on a CPU whose table is not known yet. |
| Ambient air sensor | Development aid, off by default. Reads one DS18B20 on a serial 1-Wire adapter every 5 s, or at the sampling interval if that is slower, and adds an Air table to Temperatures. Your user needs access to the port, for example through a udev `uaccess` rule. |
| Read offsets when the page opens | Curve Optimizer, off by default. The password dialog appears on the first visit to the page instead of after **Read offsets**. |
| Serial port | The device path of the 1-Wire adapter, saved with the apply button. The default is the `/dev/serial/by-id` path of a Prolific PL2303. |

A help page in the app is a possible later addition.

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

`docs/reference/tuning/ryzen_smu/scripts-vermeer-fixes.patch` modifies scripts from
[ryzen_smu](https://github.com/amkillam/ryzen_smu) and is licensed GPL-2.0, like the code it changes. It is a
reference only and is not part of the build. See [its README](docs/reference/tuning/ryzen_smu/README.md).
