# Zen Focus<!-- omit from toc -->
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
<img align="right" height="180"  src=./docs/zen-focus-logo.svg />

- [Overview](#overview)
  - [Design Goals](#design-goals)
- [Current Features](#current-features)
- [Gallery](#gallery)
- [Requirements](#requirements)
  - [Microarchitecture Support](#microarchitecture-support)
- [Performance](#performance)
  - [CPU](#cpu)
  - [Memory](#memory)
- [Build](#build)
- [Licence](#licence)

<br/>

## Overview

A lightweight application for monitoring and tuning **AMD Ryzen CPUs** on Linux via the `ryzen_smu` kernel module and other `sysfs` hardware monitoring interfaces.

It targets GNOME Shell desktop Linux environments such as Ubuntu and Fedora desktops. It does not target other desktop environments or operating systems, for other Linux alternatives checkout the excellent [zensmu](https://github.com/brauliobo/zensmu) project.

> [!important]
> **Status**: Early Development
> 
> Zen Focus is currently under active development, and features may change frequently. Tooling to support the microarchitecture-specific features of AMD Ryzen CPUs is being developed so that users can assist with testing and providing feedback.
> 
> Once stable, GitHub releases will provide binaries, DEB and RPM packages for easy installation.

### Design Goals
<a href="#gallery" title="View Gallery"><img align="right" height="360"  src=./docs/gallery/temperatures.png /></a>

1. **UI/UX**: The application follows the [GNOME Human Interface Guidelines](https://developer.gnome.org/hig/index.html) utilising GTK4 and Libadwaita Rust bindings. It features a reactive design that scales gracefully with different screen sizes, UI scaling and resolutions.
2. **Performance**: It features a low overhead design with separate reader threads for each hardware device, with a goal of `<0.01%` CPU usage per sensor or `<0.1%` CPU per monitoring chip where possible.
3. **Security**: Least privilege design. No special permissions are required to read CPU and sensor data. For writing to hardware (for example controlling PBO or Curve Optimizer), scoped elvated privileges are employed via `pkexec` only where needed. The UI does not handle elevated privileges directly.
<br/><br/>

## Current Features

- **Temperatures**: monitoring via `k10temp` and other `hwmon` chips, fans, AIO pumps, and other thermal sensors
- **Power Usage**: extensive power and voltage monitoring via the `ryzen_smu` kernel module
- **Precision Boost Overdrive**: control limits and settings via the `ryzen_smu` kernel module
- **Curve Optimizer**: control offsets via the `ryzen_smu` kernel module, with core ranking and sorting for easier management
- **Processor Information**: including topology, caches, and instruction set flags enabled in the kernel
- **Themes**: support for light and dark GTK themes and GNOME Shell accent colours
- Run in background mode with Application Indicator
- Configurable sampling and display refresh intervals
- Low overhead design with separate reader threads for each hardware device
- CLI tool `zenf` for quick temperature snapshots

## Gallery

<details>
<summary><b>Click to view</b></summary>

<br/>

**Temperatures** pane: featuring collapsible sections and temperature colour toggles
![Temperature Monitoring](docs/gallery/temperatures.png)

**Power Usage** pane: showing power, frequency, voltage and ranking information
![Power Usage Monitoring](docs/gallery/power1.png)
![Power Usage Monitoring](docs/gallery/power2.png)

**Precision Boost Overdrive** pane: allows editing PBO limits and settings
Precision Boost Overdrive pane: allows editing PBO limits and settings
![Precision Boost Overdrive Monitoring](docs/gallery/pbo.png)

**Curve Optimizer** pane: allows editing core offsets, ranking, plan descriptions and sorting information
![Curve Optimizer Monitoring](docs/gallery/curve.png)

**Processor Information** pane: showing topology, caches and instruction set flags
![Processor Information Monitoring](docs/gallery/processor.png)

**Settings** pane: allows overriding the system theme
![Settings Monitoring](docs/gallery/theme.png)

**Reactive** UI: automatically hides sidebar when window is resized
![Reactive UI](docs/gallery/reactive.png)

</details>


## Requirements

- Linux with `GTK 4.22+` (Ubuntu 26.04 & Fedora 44 or newer) and `libadwaita 1.9+`
- [akillam/ryzen_smu](https://github.com/amkillam/ryzen_smu) kernel module, installed with DKMS for continued Ryzen SMU support on kernel upgrades
- **Optional**: Application Indicator support for the system tray icon requires an extension to show the tray icon, which is included by default in Ubuntu but needs to be installed separately on stock GNOME.
- **Build**: make, Docker CE with Compose


### Microarchitecture Support

Zen Focus currently targets support for AMD Desktop Ryzen CPUs based on the following microarchitectures:

| Microarchitecture | Code Name | Status | Comments |
|------------------|--------|----------|----------|
| Zen 2 | Matisse | **No** | Looking for someone with a Zen 2 CPU to test support |
| Zen 3 | Vermeer | **Implemented** | Tested on Ryzen 5950X |
| Zen 4 | Dragon Range | **In Progress** | Access to CPU for testing shortly |
| Zen 5 | Granite Ridge | **In Progress** | Already have access to Zen 5 CPU for testing |

## Performance

Current performance is measured in terms of CPU usage and wakeups per second for each thread, both when the UI is shown and hidden.

### CPU

| Thread | Shown CPU %core | Shown Wakeups/s | Hidden CPU %core | Hidden Wakeups/s |
|--------|---------------:|----------------:|-----------------:|-----------------:|
| zenf-nct6798 | 0.6646^ | 0.1 | 0.6547^ | 0.1 |
| zenf-smu | 0.0414 | 1.1 | 0.0319 | 1.0 |
| zenf-asusec | 0.0228 | 16.1 | 0.0210 | 14.8 |
| blocking-1 | 0.0027 | 2.0 | 0.0027 | 2.0 |
| zenf-k10temp | 0.0031 | 1.1 | 0.0024 | 1.0 |
| **zenf-ui** | **0.1993** | 5.9 | **0.0003** | 0.1 |
| zenf-kraken2 | 0.0002 | 0.1 | 0.0002 | 0.1 |
| pool-spawner | 0.0000 | 0.0 | 0.0000 | 0.0 |
| gmain | 0.0000 | 0.0 | 0.0000 | 0.0 |
| gdbus | 0.0000 | 0.0 | 0.0000 | 0.0 |
| dconf_worker | 0.0000 | 0.0 | 0.0000 | 0.0 |
| async-io | 0.0000 | 0.0 | 0.0000 | 0.0 |
| [pango]_fontcon | 0.0000 | 0.0 | 0.0000 | 0.0 |
| **totals** | **0.9341** | 26.4 | **0.7132** | 19.1 |
| **excluding nct6798** | **0.2695** | 26.3 | **0.0585** | 19.0 |\

> [!note]
> ^ The `nct6798` fan sensor is CPU heavy and dominates the overall CPU usage. This comes from the kernel driver polling the sensor and not Zen Focus itself. This behaviour is also observed for the same chip in `psensor`, this is being investigated.

### Memory

| Metric | Value |
|--------|------:|
| Pss: | 46.3 MB |
| Private_Dirty: | 25.7 MB |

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
