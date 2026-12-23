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
mean, max) and `zenf` prints a temperature snapshot; power and processor panes are placeholders. See
[docs/PLAN.md](docs/PLAN.md) for the roadmap and progress.

## What works today

- Native GNOME look: libadwaita, follows the system theme and accent colour, with a Follow System / Light / Dark choice in the window menu.
- Sidebar and content layout that collapses on narrow windows.
- Settings stored in GSettings: update interval and run in background. Window size and state are remembered.
- Tray icon (StatusNotifierItem) with Open Zen Focus and Quit. Double-click or middle-click opens the window.
- Run in background (on by default): closing the window hides it and the app keeps running. If no tray host is available, closing quits instead.
- Launching the app again shows the existing window. Ctrl+Q quits.

The tray needs a StatusNotifier host. Ubuntu enables one by default; stock GNOME needs the AppIndicator extension.

## Requirements

- Linux with GTK 4.22 or newer and libadwaita. Developed and tested on Ubuntu 26.10 (Wayland), targeting Ubuntu 26.04 LTS (GTK 4.22, libadwaita 1.9). The GTK 4.22 requirement is arbitrary: it exists only for the About page logo, so a simpler static logo could allow earlier Ubuntu releases (see `docs/PLAN.md`).
- For hardware data (coming in the next phase): the [ryzen_smu](https://github.com/amkillam/ryzen_smu) kernel module, installed with DKMS. Zen Focus only reads its sysfs files and never writes.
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
