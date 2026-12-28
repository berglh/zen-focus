# Zen Focus (Rust) — Implementation Plan

A native-feeling Ubuntu/GNOME hardware monitor for Ryzen CPUs ("HWMonitor for Ryzen on Linux"),
rewritten in Rust from the Python GTK4 prototype ([zen-focus-py](../../zen-focus-py)). Live metrics come from
the `ryzen_smu` kernel module, `k10temp` and other `hwmon` chips, with minimal CPU overhead.

Status: **Phase 0 done, Phase 1 mostly done** (see Progress below). Items marked **[verify]** are not confirmed facts.

## Progress (updated 2026-12-26)

| Phase | Status |
|---|---|
| 0. Scaffolding | Done, except the CI skeleton |
| 1. UI shell replica | Mostly done. Remaining items are listed under Phase 1 in §9 |
| 2. Core, SMU/k10temp values, CLI | In progress: temperatures (with colour bands), separate sampling and display intervals, and the Processor Info pane are built. Next: the SMU reader, the Power pane and the extra sensors (AIO coolant, VRM, fans) |
| 3. Sensors everywhere, read-only quick wins | Not started |
| 4. History, graphs, export, reports | Not started |
| 5. Built-in profiling tools (no root) | Not started; prototyped as scripts on 2026-12-25 |
| 6. More sensors | Not started |
| 7. Privileged features (Curve Optimizer, PBO limits) | Started (2026-12-27): the Curve Optimizer pane reads and writes the offsets (`zenf curve read` and `write` through `pkexec`; writing added 2026-12-28, not yet tested on hardware). Profiles and the password-free option are not built; the latter waits for packaging |
| 8. Advanced tuning | Not started |

**Milestones hit**
- Docker build on `ubuntu:26.04` with the host user mapped, so `target/` is user-owned; the binaries run on the host (Ubuntu 26.10, Wayland). `make build`, `make run`, `make install-dev`.
- Cargo workspace with `zenf-core`, `zenf-cli` (`zenf`) and `zenf-ui`.
- UI shell replica of the Python app: sidebar and navigation split view, 540px collapse breakpoint, five panes, Settings bound to GSettings, About page with the theme-coloured logo and a donate link. The CSS, icons and schema are copied verbatim from the Python app and bundled with GResource.
- Window size and state persist. Colour scheme is a Follow System / Light / Dark choice stored in GSettings, chosen on a sub-page of Settings.
- Run in background (default on): single instance, close hides the window, tray icon (StatusNotifierItem via `ksni`), tray menu with Open Zen Focus and Quit, double-click and middle-click open the window, Ctrl+Q quits. If no tray host exists, closing quits.
- App icon and `.desktop` file (launcher and Activities), plus the symbolic tray icon. Confirmed working: double-click opens the app, the launcher icon shows, the tray icon is present.
- Memory profile against the Python prototype: Rust uses about a third less PSS and 40% less private memory with the default renderer (§10).

**Findings along the way**
- Icons added to `~/.local/share/icons/hicolor` are invisible until `gtk-update-icon-cache` is run, because a stale `icon-theme.cache` is trusted. `make install-dev` now refreshes it, and packages need the same (dpkg triggers do this on install).
- The `ksni` README on GitHub describes a newer API than the pinned 0.3.9 release (menu callbacks take one argument in 0.3.9).
- On this system (GTK 4.24.1) re-showing a hidden window logs `gdk_frame_timings_throttling_hint: runtime check failed`. A minimal Python/libadwaita app that only hides and re-presents a window reproduces it, so it is an upstream GTK diagnostic, not our code. It is harmless and currently left unfiltered.
- A true/false dark mode toggle cannot force light on a dark system, which is why the colour scheme is now three-way.
- Icons named by standard names (`settings-symbolic`, `open-menu-symbolic`, ...) are looked up in the active icon theme, so changing the theme (for example in Tweaks) restyled the sidebar. The icons we use are now bundled under `zenf-` names that no theme defines. They are copied unchanged from the Yaru icon theme, which is **CC-BY-SA-4.0** (see `crates/zenf-ui/resources/icons/NOTICE.md`), while the code is MIT. Icons drawn by libadwaita/GTK inside their own widgets (window controls, expander arrows, and similar) and the tray menu's Quit icon still follow the system theme.

**Known issues and gaps**
- The tray icon's recolouring on a light panel has not been checked yet (it is a symbolic icon, which the panel should recolour).
- Start/Pause in the footer toolbar is not wired (Phase 4). Reset is wired to the temperature statistics.
- The window may not take focus when opened from the tray on Wayland, because the activation token the extension sends is ignored. Not observed as a problem so far.
- `make test` and `make check` (fmt, clippy with warnings as errors) pass. There are no tests yet, so `make test` only confirms the workspace builds in test mode.
- `--background` start and the "start on login" setting are not built.

---

## 1. Goals and non-goals

### Goals
1. Look and behave like a native GNOME/Ubuntu app: libadwaita, follows system light/dark and accent colour.
2. Live metric table (Current / Min / Mean / Max) with expandable groups, matching the prototype's layout.
3. Replicate `monitor_cpu` output: per-core clocks, power, voltage, C-state residency, limits, SoC, memory clocks.
4. Read every `hwmon` chip without one slow chip stalling the others.
5. Very low overhead: no history by default, nothing redrawn while hidden.
6. Run in the background with a tray icon (psensor style).
7. A CLI that prints a one-page snapshot, for headless testing on your 9600X machine.
8. Later: opt-in history graphs, Parquet/CSV export, Markdown/HTML reports, benchmark runs, Curve Optimizer writes.

### Non-goals (for now)
- Intel/NVIDIA support as a first-class target (generic hwmon sensors will show whatever exists).
- Windows/macOS.
- A system-wide daemon. (Background running is a user-session behaviour; see §6.)
- Any write access in the first releases.

## 2. Decisions so far

| Topic | Decision |
|---|---|
| Language/UI | Rust, `gtk4-rs` + `libadwaita-rs` |
| Process model | Single process first. Run in background is **on by default** (configurable): closing the window hides it and the tray icon keeps it running. Daemon split deferred |
| Sysfs access | Read-only without root, via the `ryzen_smu` driver's own file modes (see §7). Anything that writes needs an elevation prompt **every time** |
| Kernel module | Upstream [amkillam/ryzen_smu](https://github.com/amkillam/ryzen_smu) is a hard requirement. DKMS is the recommended install. Anything we need from the driver is contributed upstream, not shipped as a fork |
| Live plotting | Native custom GTK widget (full control, fast hover). d3.js only inside exported HTML reports |
| Data/export | `arrow` + `parquet` + `csv` crates. Polars not used (can be revisited behind a cargo feature) |
| Target platform | Ubuntu 26.04 LTS primary (GTK 4.22, libadwaita 1.9). Fedora secondary. Ubuntu 24.04 is a possible later target only (hard to test) |
| Session | Wayland first. X11 not ruled out, but not designed for (GNOME 50 is expected to drop the X11 session **[verify]**) |
| Hardware scope | Vermeer (5950X, your desktop) and Granite Ridge (Zen 5, your 9600X). Layouts are data, not code |
| Repo/name | New repo, keep Zen Focus name, branding, design |
| Build | Docker for build/test, run the binary on the host. `.deb` and `.rpm` releases later via GitHub/GitLab CI |
| History | Off by default. Option to enable on startup (default off) |
| Default stats | Current / Min / Max / Mean per sensor (Welford), no per-sample storage. **Always updating**, whether or not the window is visible or history is recording |
| Start / Pause | Controls **history, graphing and sample collection** only. It never pauses the current/min/max/mean stats |
| Reset | Resets **all** metrics: min/max/mean, and clears any recorded history |
| Licence | MIT for now. Flagged for discussion later (§11) |
| Binary names | CLI `zenf`, GUI `zenf-ui`. Crates use the `zenf-` prefix (§4.1) |
| Order of work | UI shell → SMU/k10temp values → hwmon → history/graphs/export → advanced |
| Later | Benchmarks, GPU/NVMe/fan sensors, Curve Optimizer |

## 3. What the investigation found

These facts shape the design.

**Environment**
- Host is Ubuntu 26.10 on Wayland/GNOME. It has Docker 29, but no Rust and no GTK dev packages, so Docker builds are the right call.
- Ubuntu 26.04 ("resolute") ships GTK 4.22.2 and libadwaita 1.9.0.
- Current crates: `gtk4` 0.11.5, `libadwaita` 0.9.2, `raw-cpuid` 11.6.0, `ksni` 0.3.9, `ashpd` 0.14.3, `zbus` 6.8.0, `arrow`/`parquet` 60.2.0, `csv` 1.4.0.

**ryzen_smu**
- Granite Ridge is supported (family 0x1A, model 0x44), so the 9600X works. Strix Point and Strix Halo are also in the driver. No Turin (EPYC 9005) codename exists, so server parts are out of scope.
- `pm_table` is a plain read and returns the whole table (2288 bytes on your 5950X). Each read makes the driver ask the SMU to refresh it, so polling should stay at 100 ms or slower.
- `smn` needs a **write** (address) before the read. The prototype used it only to count CCDs. We can get the CCD count from `k10temp` (`Tccd*`) or CPUID instead and avoid any write access.
- File modes come from the driver. In the tree you are running (and the commit you linked), `drv.c` sets `S_IRUSR | S_IRGRP | S_IROTH` on read-only attributes, and adds `S_IWUSR` for read/write ones, so every file is world-readable and only root can write. That is why `pm_table` could be read without sudo. The minimum Zen Focus needs is read access to `pm_table`, `pm_table_version`, `pm_table_size`, `version`, `codename`, `mp1_if_version` and `drv_version`.
- The RSMU docs list a PBO scalar and per-core overclock commands, but **no Curve Optimizer command**. That needs separate research (§11).

**PM table layout (Vermeer `0x00380805`, derived from your idle/load dumps)**

| Offset | Meaning | Notes |
|---|---|---|
| `0x000` / `0x004` | PPT limit / used (W) | limit reads 4096 with no BIOS limit |
| `0x008` / `0x00C` | TDC limit / used (A) | |
| `0x010` / `0x014` | Thermal limit / temp (°C) | |
| `0x020` / `0x024` | EDC limit / "used" (A) | the second field always equals the limit, so it is not a measured current. Both read 0 under some BIOS PBO settings |
| `0x028` / `0x02C` | VID limit / value (V) | `0x02C` reads about 0.17 V above the core voltage under load: likely the requested voltage before load-line droop. Peaks near 1.50 V on single-core boost |
| `0x060` | CPU power (W) | matches the sum of per-core power |
| `0x064`, `0x0B4`, `0x0B8` | SoC power, voltage, current | |
| `0x0B0` | SoC voltage target (V) | followed a BIOS change from 1.0 to 1.1 V, with `0x0B4` about 19 mV below |
| `0x0C0`, `0x0C4`, `0x0C8`, `0x0CC` | FCLK, FCLK avg, UCLK, MEMCLK (MHz) | from `ryzen_monitor`; all read 1867 here (1:1:1), so UCLK and MEMCLK are not told apart. `0x128` and `0x138` are frequency table entries |
| `0x220`, `0x224`, `0x228`, `0x22C` | cLDO VDDM, VDDP, VDDG IOD, VDDG CCD (V) | from `ryzen_monitor`; VDDP and both VDDG followed BIOS changes, each about 3 mV below a round setting. VDDM has not changed, so it is unverified |
| `0x2B0` + 4·i | core power (W) | 16 floats |
| `0x2F0` + 4·i | core voltage (V) | |
| `0x330` + 4·i | core temperature (°C) | 64 °C under load |
| `0x3F0` + 4·i | target (requested) clock (GHz) | the clock the firmware asks for. Equals the effective clock at stock; was 5 to 8% above it under clock stretching. Not what `/proc/cpuinfo` shows |
| `0x430` + 4·i | effective clock (GHz) | averaged over sleep, so idle cores read near 0. Matches the kernel's `cpuinfo_avg_freq` within 5 MHz under load. Dividing by C0 gives the running clock only above about 5% C0 |
| `0x470`, `0x4B0`, `0x4F0` + 4·i | C0 %, C1 %, C6 % | the three sum to ~100% |

**Findings from the 5950X tuning session (2026-12-25, BIOS 5044, SMU 56.76.0).** Measured with the scripts kept in `docs/reference/tuning/` (`core_boost.py`, `set_limits.py`, `sweep_ppt.sh`, `final_bench.sh`), whose README explains the method; the write-up is `docs/reference/tuning/5950X-X570I-tuning.md`.
- **Sampling window.** Each table value covers about 1 ms: under back-to-back reads the values change every 0.6 to 2 ms, and a 100 ms load burst shows as a clean step. At one read per second a reader sees one millisecond in a thousand, so idle values jump. Averaging many reads (for example every 10 to 100 ms) is needed for stable figures.
- **Slot order.** Per-core slot `i` is `core_id` `i` (logical CPUs `i` and `i + 16`), verified by loading one core at a time on both CCDs.
- **Live limits.** PPT/TDC/EDC limits in the table update at once when changed, so the table is the read-back for any limit write.
- **EDC is not reported as a current.** Its "used" field equals the limit. Its effect can only be judged by clocks and work done.
- **Clock is not work.** A low EDC (100 A at 180 W) raised the reported clock by 145 MHz while stress-ng did 7% less work: the CPU throttles instructions. Work per MHz (bogo-ops per MHz) exposes it. Any benchmark feature must report work done, not only clocks.
- **Lowering EDC raised clocks at the same power** down to about 110 A (EDC 120 at 180 W: +2.2% work over EDC 190). The mechanism is not known.
- **All-core plateau.** With the stock curve the 5950X stopped at about 186 W / 137 A with no limit reached: a voltage/reliability limit. Curve Optimizer moves it; higher power limits do not.
- **Per-core clocks under a package limit are identical.** Showing 16 identical rows is noise; the UI should collapse them.
- **Preferred-core ranking.** `acpi_cppc/highest_perf` equals `amd_pstate_prefcore_ranking` (readable without root). It predicted the two best cores, but not the order of the rest.
- **Memory overclock cost.** DDR4-3733 with FCLK 1866 MHz raised SoC power from 4.8 to 16 W. At a fixed 180 W PPT that took 11 W from the cores: all-core −29 MHz (−0.7%), compute work −0.4%, single-core unchanged within noise. PPT must include SoC power.
- **Board sensors.** VRM temperature comes from `asusec` (label `VRM`); AIO coolant from `kraken2` (label `Coolant`, with `Pump` and `Fan` speeds). The Kraken's fan reads 0 when its fans run from a motherboard header.

Granite Ridge's layout is unknown. We capture idle/load dumps on the 9600X and derive it the same way (see §9, Phase 2).

**Lessons from the Python prototype**
- `zf/data/sensors.py` reads temperatures with `os.pread(fd, 1, 0)`: one byte, which drops all but the first digit.
- Counts stored in a `float16` stop incrementing at 2048, so running means freeze after about 34 minutes at 1 Hz. In Rust use `f64` for the mean and `u64` for the count.
- `k10temp.py` hard-codes `/sys/class/hwmon/hwmon2/...`. hwmon numbering changes between boots, so discover by chip `name` instead.
- The `ColumnView` model is rebuilt every second. In Rust, update properties on existing row objects and only refresh visible rows.
- Relative asset paths (`css/...`, `icons`) mean the app only starts from one directory. Rust embeds assets with GResource.
- Your idea of one read thread per device is the right fix. Sysfs reads cannot be made async; some chips (the Super I/O chip behind `nct67xx`, for example) block for a register refresh cycle, so a slow chip must only delay itself.

## 4. Architecture

### 4.1 Workspace layout (single Cargo workspace)

*Code structure, 2026-12-24:* `zenf-core` modules are `hwmon`, `monitor`, `stats`, `thermal` (colour bands), `smu` (PM table values), `cpuinfo/` (parsing, caches, the AMD codename table and the feature catalogue as separate files) and a test-only `testutil`. In `zenf-ui`, reusable rows live in `constructors/list_box.rs`, GSettings keys are typed constants in `config.rs`, and lists, cards and expanders use libadwaita's own styles (`.boxed-list`, `.card`, the `--card-*` variables) so they match the GNOME Settings app in both styles. The Python-era CSS (a fixed overlay row colour and a 1px margin as the row separator) was retired on 2026-12-24 and kept as a comment at the bottom of `application.css`. See `AGENTS.md` for the conventions.


```
zen-focus/
├── Cargo.toml                  # workspace
├── crates/
│   ├── zenf-core/              # no GTK. sensors, providers, stats, layouts, history ring
│   ├── zenf-export/            # parquet / csv / markdown / html report writers
│   ├── zenf-cli/               # `zenf` binary, no GTK dependency
│   ├── zenf-ui/                # `zenf-ui` binary: GTK4 + libadwaita app, tray, chart widget
│   └── zenf-helper/            # (later) privileged helper for writes
├── data/                       # .desktop, metainfo, icons, polkit policy, GSettings schema
├── layouts/                    # PM table layouts (TOML): vermeer_00380805.toml, ...
├── docker/                     # Dockerfile.build, Dockerfile.fedora, compose
├── docs/
└── packaging/                  # cargo-deb / rpm metadata, CI
```

Keeping `zenf-core` and `zenf-cli` free of GTK matters: the CLI must run on a machine without GTK libraries (your 9600X box) and be reusable by the GUI.

### 4.2 Data flow

```mermaid
flowchart LR
  subgraph Readers["Reader threads (one per device)"]
    HW1["hwmon: k10temp"]
    HW2["hwmon: nct6798"]
    HW3["hwmon: nvme / others"]
    SMU["ryzen_smu: pm_table"]
  end
  HW1 --> Reg
  HW2 --> Reg
  HW3 --> Reg
  SMU --> Reg
  Reg["Sensor registry\n(latest value + min/max/mean per sensor)"]
  Reg -->|"GLib timer, only when visible"| UI["GTK UI (ColumnView, charts)"]
  Reg -->|"only if history enabled"| Ring["History ring buffers"]
  Ring --> Export["zenf-export: parquet / csv / md / html"]
  Reg --> CLI["zenf-cli snapshot"]
```

### 4.3 Threading and slow devices

**How sensors are read (measured on the dev machine, 2026-12-23).** Each reader keeps its sysfs files open and calls `pread(fd, buf, 0)` once per interval. A `k10temp` read took 2.2 µs this way, against 12.6 µs for open, read and close every time. hwmon attributes cannot be waited on (`poll` and `inotify` do not report changes), and there is no way to batch reads, so polling is the only option; `libsensors` would do the same reads with an extra library. Other chips are much slower than `k10temp`: nvme about 290 µs per read, jc42 about 1 ms, nct6798 usually 12 µs but up to 357 µs, asusec up to 249 µs. That is why there is one thread per device.
- One thread per hardware device (hwmon chip, the SMU `pm_table`), not per sensor. Sensors on one chip are read sequentially, since they share a bus.
- Each device has its own interval. Defaults come from the global setting, with a per-device floor. Any device with a fan or pump (RPM) sensor, other than motherboard sensors outside a Super I/O chip (`asusec`), is read at the slower of the sampling interval and the `fan-interval` setting (whole seconds, 1 to 30, default 5 s; 2026-12-26). On the ASUS X570-I the `nct6798` read goes through ACPI WMI and costs about 69 ms of CPU per refresh, run on the CPU (wall time equals CPU time, no blocking), with no stall on other cores. The driver caches the chip for about 1.5 s, so a refresh happens every max(poll interval, about 2 s). Measured at 1.0 s sampling, `nct6798` used 3.33% of a core at fan intervals of 1 s (and 2 s), 1.35% at 5 s and 0.66% at 10 s; the whole app with the window closed used 3.46%, 1.47% and 0.77%, the rest being a steady 0.12% (single runs of 60 s in 10 s slices, nanosecond `schedstat` times). psensor pays the same cost (about 3.3% of a core). The chip is read as a whole, so an AIO's coolant temperature follows the same interval. **Improvement to make:** limit the polling of temperatures to 1 s (they currently follow the sampling interval down to 0.1 s), while SMU values stay fast for tuning.
- Readers keep file descriptors open and use `pread(fd, buf, 0)` into a fixed stack buffer. They parse integers without allocating.
- Each reader publishes into the registry (lock-free latest value via atomics or `arc-swap`) and updates its own stats. No locks are shared between devices.
- Per-device health: last successful read time, last read latency, consecutive failures. The UI marks a sensor *stale* if it has not updated for N intervals. This is also a diagnostic view, like your timing instrumentation.
- Sleeping uses `park_timeout`, so pause, resume and quit wake threads instantly.
- A blocked read can leave a thread in uninterruptible sleep. On quit we do not join reader threads; we exit the process.
- The GUI never reads sysfs; it only reads the registry on its own timer. When the window is hidden or minimised, the UI timer stops. Reader threads and the Current/Min/Max/Mean stats keep running regardless of window state or recording state.

### 4.4 Statistics (always on)
Per sensor: `current`, `min`, `max`, `mean` (Welford: `mean += (x - mean) / n`, `n: u64`), `n`. Memory is about 48 bytes per sensor. These always update. They do not depend on the window being visible or history being recorded.

**Reset** bumps a single epoch counter that every reader observes, so it is instant and race-free. It resets min/max/mean/`n` for all sensors and clears all recorded history.

### 4.5 History (opt-in recording)
- Structure-of-arrays ring buffers: one shared timestamp ring plus a `Vec<f32>` per sensor. Allocated only when recording starts.
- **Start/Pause** controls recording (history, graphs, and sample collection into the rings). Pausing keeps what was recorded; Start resumes; Reset clears it. The stats in §4.4 are unaffected.
- The "enable history on startup" setting (default off) simply presses Start at launch.
- Capacity is configurable (default one hour at 1 Hz is about 14 KB per sensor).
- Charts decimate by min/max per pixel column, so drawing cost depends on window width, not history length.

### 4.6 Layouts for the SMU `pm_table`
- A layout is a TOML file keyed by `pm_table_version`, listing named fields and offsets: scalars, and arrays defined by `base`, `stride`, `count`.
- On startup read `codename` and `pm_table_version`, pick the layout, and map it to sensors. An unknown version shows a clear message and a raw-dump option, never wrong numbers.
- Tooling: `zenf dump-pm --idle/--load` writes dumps and a diff report (the workflow used for Vermeer), so adding Granite Ridge is a data task.
- Layouts are derived from our own dumps. Other projects' offset tables are reference only, since `ryzen_smu` is GPL and this project is MIT for now (§11).
- Inspiration: `ryzen_smu` `smu.c` (codename and table-size detection).

## 5. UI and UX

### 5.1 Native look
- `adw::Application`, `adw::ApplicationWindow`, `adw::NavigationSplitView` (collapses under 540 px, as in the prototype), `adw::ToolbarView`, `adw::PreferencesPage`.
- Colours: use libadwaita named colours (`@accent_bg_color` and friends) in CSS, so the system accent and dark/light apply with no custom code. The prototype's manual dark-mode toggle is now a Follow System / Light / Dark choice in the window menu, backed by the `color-scheme` GSettings key (done in Phase 1).
- Symbolic icons recolour automatically. The full-colour logo uses GTK 4.22's native SVG support (`gtk::Svg`) with symbolic foreground and accent colours, so it follows the theme and the system accent (see §11).
- Assets go in GResource; no relative paths.

### 5.2 Layout (same as the prototype)
- Sidebar: Temperatures, Power Usage, Processor Info | Settings, About.
- Content: `gtk::ColumnView` + `TreeListModel`: Metric, Current, Min, Mean, Max, with expandable groups (for example Tdie → Tccd1/Tccd2, CPU → cores).
- Footer toolbar: **Start/Pause** (history, graphing and sample collection only; stats keep updating), **Reset** (all metrics and recorded history), **Save snapshot** (later: Export).
- Row items are GObjects with properties; value changes notify only the bound cells.
- A "Processor" pane shows identity, codename, topology, caches, frequency limits and instruction set flags. The values come from `/proc/cpuinfo` and sysfs, not `raw-cpuid` (see Phase 2 in §9).

### 5.3 Background and tray (implemented in Phase 1)
1. **Single-instance app**: `gio::Application` with a stable ID owns the process. A second launch just raises the window.
2. **Close hides, Quit quits** (when "Run in background" is on, the default): the window's close request hides it instead of destroying it, and the app keeps running. Quit via tray menu, window menu, or Ctrl+Q. With the setting off, closing the window quits.
3. **Tray icon**: StatusNotifierItem over D-Bus (`ksni`, blocking API on `async-io`). Menu: Open Zen Focus, Quit. Double-click and middle-click open the window. Later: Start/Pause recording and Reset, plus an optional tooltip with a headline metric. The tray thread triggers app actions (`show-window`, `quit`) on the GTK main loop.
4. **Ubuntu ships AppIndicator support**, so this works out of the box there. Stock GNOME and Fedora need the AppIndicator extension; KDE supports it natively. The AppIndicator extension handles clicks itself: a single click opens the menu after the double-click interval, a double-click calls `Activate`.
5. **Safety fallback**: if no tray host is available (or it goes offline), closing the window quits, otherwise the app would be invisible.
6. **Autostart**: ship an XDG autostart entry (`--background`, no window on login), controlled by the "Start on login" setting. If we ever ship Flatpak, use the Background portal via `ashpd` instead. Not built yet.
7. **While hidden**: readers keep running, the UI timer is stopped, and no redraws happen (readers arrive in Phase 2).
8. **Icons**: the tray uses the symbolic icon `com.github.berglh.zen-focus-symbolic` and the launcher uses `com.github.berglh.zen-focus`, both installed in the hicolor theme. The icon cache must be refreshed after installing them.

### 5.4 Settings
Update interval, start on login, run in background on close (default **on**), enable history on startup (default **off**), history length, export format (`csv` / `parquet` / `json`), theme.

Implemented so far: update interval and run in background (Settings pane), window size/state and `color-scheme` (Settings > Appearance). The schema also has `start-on-startup` and `save-format` keys carried over from the Python app, not yet used.

### 5.5 CLI (for the 9600X)
`zenf` has no GTK dependency.
- `snapshot` prints a one-page report: text by default, with `--format json|md|html`.
- `watch` refreshes in the terminal.
- `dump-pm` captures idle/load PM tables for layout work.
- `--samples N --interval S` gives min/max/mean over a short run.
- Runs unprivileged when sysfs permissions allow it.

### 5.6 Power pane (design, 2026-12-26)
Modelled on GNOME Settings > Power: groups of rows, level bars, no custom chrome.
- **Package limits:** PPT, TDC and EDC as `Gtk.LevelBar` rows, like battery bars: the bar is the live value and its scale is the limit when the table reports one, otherwise the highest value seen. Min and mean in a tooltip (or as markers if a level bar can show them cleanly). The value and limit as text on the right. EDC carries a note that the table reports its limit, not a measured current.
- **Package:** package power (PPT used), core power, SoC power, core voltage, FCLK/UCLK/MCLK.
- **Cores:** per-core clock, C0 residency, power, voltage and temperature. The clock source is a setting: SMU effective (default), SMU requested, kernel (`cpuinfo_avg_freq`); optional extra columns to compare them. When every core runs the same clock (a package limit holds), show one row.
- **Boost ceiling:** `cpuinfo_max_freq` (it rises with the BIOS boost override: 5086 to 5276 MHz with +200). Labelling it as an override needs the part's stock ceiling, which is not exposed directly (research).
- **Later (Phase 7):** limits become editable through the privileged helper.

### 5.7 Extra sensors (design, 2026-12-26)
Added generically, not per board: sensors are matched by hwmon chip name and label, case-insensitive.
- **Liquid cooling:** any sensor whose label contains "coolant" is an AIO. Its chip's pump and fan speeds are shown with it, in one group. A fan that reads 0 RPM on that chip (fans on a motherboard header) is hidden.
- **Motherboard:** temperatures and fans labelled "VRM" or "Chipset" (asusec on ASUS boards). Outside a Super I/O chip they follow the sampling interval, not the fan interval.
- **Fans:** `fan*_input` from the Super I/O chip (nct67xx and similar) in a Fans group, in RPM. Fans reading 0 are hidden.
- Sensors that return an error on read (asusec `temp2` returns ENODATA here) are skipped at discovery.
- Later (Phase 3): a Settings page to show or hide each detected sensor and give chips and sensors custom labels.

## 6. Plotting and reports

**Live charts (Phase 4)**
- A custom `gtk::Widget` subclass drawing through `GtkSnapshot` (GPU-backed paths), not a Cairo `DrawingArea`.
- Hover: `EventControllerMotion` drives a crosshair and tooltip showing values at that time. Redraw only on a new sample or a pointer move, never on a timer when idle.
- Axes, multi-series, per-series colours from the accent palette, click-to-hide series.
- Offscreen or hidden charts do no work.

**Exports (Phase 4)**
- Parquet and CSV streamed from the ring buffers, with long form (`timestamp, sensor, value`) and an optional wide form.
- Markdown report: tables of min/mean/max plus a short system description.
- HTML report: a single self-contained file with embedded JSON data and an inlined d3.js (ISC licence). This is the place for rich d3 charts.
- All writers live in `zenf-export` and are reachable from both the GUI and CLI (`report --input run.parquet`).

## 7. Privileges and writes

**Principle: read-only without root.** Anything that writes, now or later, requires an elevation prompt each time.

- **Reads (default)**: rely on the driver's own file modes (see §7.1). No udev rule, group or helper is needed for reading. The files are not writable by the user.
- **Never grant write access** to `smn`, `smu_args`, `rsmu_cmd`, `mp1_smu_cmd` or `hsmp_smu_cmd` to non-root users (through udev, tmpfiles, ACLs or driver modes). Writing `smn` is arbitrary hardware register access, so handing it out would be a privilege-escalation path.
- **Writes (stretch goal)**: a separate `zenf-helper` binary in `/usr/libexec`, started through `pkexec` with a polkit action whose default is `auth_admin` (not `auth_admin_keep`, so the prompt appears every time).
  - The helper accepts a small typed command (for example "set Curve Optimizer offset for core N to value V"), validates ranges, and refuses anything else. No generic "write this value to this file".
  - The GUI never runs as root. The helper exits after each command.
  - Every write is logged, and the UI shows the previous value for revert.
- **Safety**: confirm dialogs, conservative bounds, and "reset to BIOS values" always available. Undervolting can crash the machine, which is also why it is a late phase.
- **Privileged reads.** Reading Curve Optimizer offsets also needs a mailbox command, so it goes through the helper too. The Curve Optimizer pane is built lazily: opening it triggers the GNOME polkit prompt, and nothing privileged runs at startup. A driver attribute that exposes the offsets read-only (§7.1) would remove the prompt for reads.
- **Verified commands (5950X, SMU 56.76.0).** Curve Optimizer read: MP1 `0x48` with the core mask `(ccd << 28) | ((core % 8) << 20)` in argument 0, signed result (all 0 at stock). PPT/TDC/EDC writes: RSMU `0x53` / `0x54` / `0x55` with the value × 1000; lowering is always enforced, raising above the BIOS values was not applied once and applied later (cause unknown). Every write must be checked by reading the limit back from the PM table. Other generations need their own verified IDs; unknown IDs can freeze the SMU (reported on Granite Ridge).
- **Open decision: an optional "unlocked" mode.** The maintainer suggested a non-default install option, behind a clear damage warning, that makes the SMU writable without a prompt. Opening the mailbox files (`smu_args`, `rsmu_cmd`, `mp1_smu_cmd`, `smn`) to the user would let any process running as that user send any command, including arbitrary register writes through `smn`, which conflicts with the rule above. A narrower alternative with the same convenience: an optional polkit rule that lets the active local user run `zenf-helper` without a password, so only the helper's typed, validated commands are allowed. To decide before Phase 7.

**Until packaging (2026-12-27).** Development builds run the privileged read with `pkexec` on a binary in the build tree, with no installed helper or polkit action. **Packaging must address this:** install the privileged program root-owned (for example `/usr/libexec`) with its own polkit action, because a program in a user-writable folder can be replaced before it runs as root. A password-free exception must never point at a user-writable file.

**Follow-up: infer the Curve Optimizer mode (2026-12-28).** The maintainer sets Curve Optimizer in the AMD Overclocking menu of the BIOS (not the ASUS section) to each of disabled, auto, all-core and per-core, rebooting in between. For each, record the offsets (`zenf curve read`), PM table dumps and the PBO limits, and compare. Also look for other Curve Optimizer values the SMU can report, using only command IDs verified from a published source for Vermeer. If the SMU cannot tell the modes apart, check whether the setting shows in a UEFI variable under `/sys/firmware/efi/efivars` (undocumented, may move between BIOS versions).

Found already (2026-12-27, per-core mode): the world-readable `AOD_SETUP-5ed15dc0-…` variable (1024 bytes plus 4 bytes of attributes) holds the 16 offset magnitudes as 16-bit values from byte `0x1b4` of its data, matching the SMU. The signs and the mode are not yet located. A copy for comparison is in `target/curve-mode/` (not in git).

**All-core and PBO scalar x5 (2026-12-28).** Only four bytes of `AOD_SETUP` data changed from the per-core copy:

| Offset | Per core | All cores, x5 | Reading |
|---|---|---|---|
| `0x0a4` | `0x0f` | `0x01` | PBO scalar: auto, then manual |
| `0x0a5` (32-bit) | 100 | 500 | PBO scalar x 100 |
| `0x170` | 2 | 1 | Curve Optimizer mode: per core, all cores |

Not yet confirmed, from unchanged bytes: `0x171` all-core sign, `0x172` all-core magnitude (10), `0x174` to `0x183` per-core signs (all 1, so 1 = negative). Disabled and auto are not yet captured. No Curve Optimizer mode flag was found in the PM table, though there is no per-core PM dump from the same BIOS settings to compare against.

**PM table has no all-core/per-core flag (2026-12-28).** With -10 on all cores, set once as all-core and once as per-core and nothing else changed, every `pm_table` value that was steady across 30 reads in both boots was identical. The mode cannot be told from the table. Disabled and auto were not compared.

**Later: Curve Optimizer profiles.** Edit the offsets, save a profile only after they were applied successfully, and optionally load a profile at start-up.

### 7.1 Driver requirements and upstream contributions

Zen Focus requires the upstream [amkillam/ryzen_smu](https://github.com/amkillam/ryzen_smu) module. We do not ship a fork; anything we need from the driver goes upstream as a pull request.

- **Install**: DKMS (the repo already has a `dkms.conf`), so the module rebuilds with kernel updates. Packages declare it as a recommended dependency and document the install. The app checks for the driver at startup and shows an onboarding message with instructions if it is missing, rather than failing silently.
- **Version check**: read `drv_version` (currently `0.1.7`) and refuse or warn below the minimum we test against.
- **File modes (your commit)**: the commit makes attributes readable by all users (`S_IRGRP | S_IROTH`) while writes stay root-only (`S_IWUSR`). That gives unprivileged reads with no extra packaging. Points to consider before sending it upstream:
  - It applies to **all** attributes, including the read/write ones (`smn`, `smu_args`, `rsmu_cmd`, `mp1_smu_cmd`, `hsmp_smu_cmd`). Zen Focus only needs the read-only ones. A non-root user cannot do anything useful with the others, because a read of `smn` needs a root-written address first.
  - Narrower alternatives that upstream may prefer: apply the wider mode only to `__RO_ATTR`, or add a module parameter (for example `user_read=1`) defaulting to the current restrictive behaviour.
  - Reading `pm_table` makes the driver run an SMU command, so any local user can trigger SMU traffic. This is bounded by the driver's mutex but is worth stating in the PR description.
- **Other upstream candidates**: Granite Ridge PM table layout documentation, and anything the Phase 2 dump tool reveals about table versions and sizes.
- **Tests**: our core reads sysfs through an overridable root, so driver behaviour can be mocked in CI without hardware.

## 8. Build, run and release

### 8.1 Dev loop (Docker for build, host for run)
- `docker/Dockerfile.build` is based on `ubuntu:26.04` with `rustup`, `build-essential`, `pkg-config`, `libgtk-4-dev`, `libadwaita-1-dev`, and `cargo-deb`.
- Run with `--user $(id -u):$(id -g)` and bind-mount the repo and `target/`, so build artifacts are owned by you (not root). Docker needs `sudo` on the dev machine, which the Makefile does by default (`make SUDO= ...` to turn it off).
- Named volumes cache `~/.cargo/registry` and `target/` for fast rebuilds.
- Compose targets: `build` (also compiles the GSettings schema), `test`, `clippy`/`fmt`, `package-deb`, `package-rpm`. Implemented so far: `build`, `debug`, `test`, `check`, `fmt`, `shell`, `clean`. Run on the host: `run`, `run-cli`, `install-dev`, `uninstall-dev`.
- The binary is built on 26.04 and run on your 26.10 host. It needs the runtime libs installed on the host (`libgtk-4-1`, `libadwaita-1-0`, normally present on GNOME Ubuntu).
- Unit tests run in Docker with recorded sysfs and `pm_table` fixtures (a `--sysfs-root` override points the core at a fake tree). No hardware is needed in CI.

### 8.2 Release
- Versioning from git tags.
- `.deb`: `cargo-deb`, built in the Ubuntu container. Installs the binaries, `.desktop`, icons, metainfo and (later) the polkit policy. The `ryzen_smu` DKMS module is a documented recommended dependency, not bundled.
- `.rpm`: `cargo-generate-rpm` or `rpmbuild` in a Fedora container.
- CI on GitHub Actions and GitLab CI, using the same Docker images: fmt, clippy, tests, then package on tag, then upload release assets.
- CLI is also shipped as a standalone tarball for servers.
- Optional later: Flatpak. It would need review of what `/sys` access the sandbox allows.

### 8.3 Compatibility
- Primary: Ubuntu 26.04 (GTK 4.22, libadwaita 1.9). Newer APIs are fine.
- GTK 4.22 is a real runtime minimum today, but only because of the About logo (`gtk::Svg`). It is an arbitrary, trivial requirement: simplifying the logo would lower the floor to roughly GTK 4.12 (see "Review later" in §11).
- Fedora: supported on a best-effort basis through the Fedora container.
- Ubuntu 24.04 (GTK 4.14, libadwaita 1.5): not a target for now, as it is hard to test. It would become feasible if the logo is simplified and the Cargo feature flags (`v4_22`, `v1_9`) are lowered; revisit later.

## 9. Phased roadmap

Each phase ends with something you can run and judge.

### Phase 0 — Scaffolding (small) — done
- [x] New repo, workspace, Dockerfile, compose, Makefile.
- [x] Hello-world libadwaita window built in Docker and launched on the host.
- [x] GSchema, GResource, icons imported from the Python project (the project's own SVGs only; the stock images in `ryzen_gtk` are third-party and should not be shipped).
- [x] Lint and format gates: `make check` (rustfmt `--check` and clippy with `-D warnings`) passes.
- [ ] CI skeleton (GitHub Actions / GitLab CI) that runs the same gates in the Docker image.
- **Done when**: `make build` produces a binary that opens on Wayland. ✔

### Phase 1 — UI shell replica — mostly done
- [x] Sidebar and navigation split view, all five panes, Settings bound to GSettings, About page.
- [x] Content header/footer toolbar, colour scheme choice (Follow System / Light / Dark), window state persistence.
- [x] Tray and background behaviour (§5.3): single instance, hide on close, tray icon with Open and Quit, double-click and middle-click to open, Run in background setting.
- [x] App icon and desktop file for the launcher, `make install-dev` for development builds.
- [x] **Launcher icon colours** (done 2026-12-23, confirmed by the maintainer): the foreground shapes of `data/icons/hicolor/scalable/apps/com.github.berglh.zen-focus.svg` are now `#ffffff` (keeping their opacities, so white and grey) with the orange accent hardcoded at `#ff7800`, matching the About logo in dark mode. On a light launcher the white shapes are faint; a dark backing plate is an option if that matters.
- [ ] Footer toolbar: Reset is wired to the temperature statistics (Phase 2); Start/Pause stays a placeholder until Phase 4.
- [ ] `--background` start flag and the "Start on login" setting (XDG autostart).
- [ ] Confirm the tray icon recolours on a light panel; confirm the Light colour scheme visually.
- [ ] Decide whether to pass the Wayland activation token so the window gains focus when opened from the tray.
- **Done when**: looks like the prototype screenshot, follows system theme and accent, hides to tray and restores. ✔ (apart from the open items above)

### Phase 2 — Core + SMU/k10temp live values + CLI — in progress
- [x] `zenf-core`: Welford stats (`stats.rs`), hwmon discovery by chip name with a fake-tree test helper (`hwmon.rs`), and a `Monitor` with one reader thread per device, a live interval and an epoch-based reset (`monitor.rs`). Unit tests cover all three. Written, **not yet built or run**.
- [x] `k10temp` temperatures (Tctl, Tccd1, Tccd2 on the dev machine; no Tdie or limits exposed). Built and running (confirmed by the maintainer, 2026-12-23).
- [x] GUI: the Temperatures pane shows a table per monitored device (CPU / k10temp) with Current/Min/Mean/Max, refreshed only while on screen; a Reset button in the footer restarts min/max/mean. Built and running (confirmed by the maintainer, 2026-12-23).
- [x] `zenf` prints a one-page snapshot of the temperatures (1 s of samples at 100 ms). Built and running (confirmed by the maintainer, 2026-12-23).
- [~] **Colour the temperature values** (maintainer request, 2026-12-23; first slice written 2026-12-24, **not yet built or run**). Bands relative to the thermal limit: red within 5 °C of it, orange within 10 °C, yellow within 20 °C (constants in `zenf-core::thermal`), light blue below a "cool below" threshold (default 45 °C, a good value for Zen CPUs), the normal colour otherwise. Each of Current, Min, Mean and Max is coloured by its own value. Without a limit only cool and normal exist. **Where the limit comes from:** a chip's `tempN_crit` when it has one (`hwmon::Sensor::limit`); for the CPU, `k10temp` has none, so the `ryzen_smu` PM table is read once at startup (`thermal::cpu_thermal_limit`, offset `0x010` for Vermeer table version `0x00380805`, which reads 90.0 on the 5950X); otherwise the user's "CPU thermal limit" setting (0 means automatic). Granite Ridge has no known layout yet, so on the 9600X the limit must be set by hand until its table is decoded. **Colours:** libadwaita palette colours (`--blue-2`, `--yellow-3`, `--orange-3`, `--red-3`) converted to the standalone colour with `oklab(from ... var(--standalone-color-oklab))`, which libadwaita defines as darker in the light style and lighter in the dark style, for legibility; the plain palette colour is the fallback. Critical values are also bold. **Performance:** a cell's CSS class is changed only when its value crosses into another band (the last band per cell is cached), and the setting can be switched off. Settings: `colour-temperatures` (default on), `cool-below`, `thermal-limit`. To do: build and check legibility in light and dark, measure the redraw cost against the 0.10% baseline at 0.1 s / 1.0 s before keeping the default on, and decide whether the warm and hot shades are distinct enough in the light style. Not yet: other chips (NVMe, GPU) with their own `crit` limits, which the table supports once they are monitored.
- [x] **Separate the sampling interval from the draw interval** (maintainer request, 2026-12-23; done and confirmed working). New `refresh-interval` GSettings key (default 1.0 s, range 0.1 to 10 s) with a Settings row that explains the overhead (about 0.7 ms of CPU per redraw). The Temperatures `Refresher` uses it, while `interval` stays the sampling interval. Measurements are in §10: sampling at 0.1 s costs nothing measurable; the redraw is what costs CPU (0.1 s / 1.0 s: 0.10%, hidden: about 0.00%, 0.1 s / 5.0 s: 0.05%). Still open: skip redraws when no value changed.
- [x] Settings rows use the same background as the About rows (`.settings-group row` in `application.css`). Written; not explicitly confirmed on screen in both colour schemes.
- [x] **Processor Info pane** (2026-12-24; built and running, confirmed by the maintainer; the last separator CSS tweak is not yet confirmed). `zenf-core::cpuinfo` reads `/proc/cpuinfo` (identity, flags, topology) and sysfs (caches under `cpu*/cache`, frequencies and boost under `cpufreq`), with the paths overridable for tests. The pane uses the About pane's list style for the rows and chips for the flags: supported tinted, missing dimmed, other-vendor flags hidden. The codename is looked up from the AMD family and model in `AMD_ARCHITECTURES`; Intel and unknown models get no codename rows. **Decision:** use the kernel's flag names instead of the `raw-cpuid` crate named earlier. It needs no dependency or `unsafe`, matches `lscpu` and shows what the kernel has enabled. The trade-off is that a feature the CPU has but the kernel hides will not show; `raw-cpuid` can be added later for anything the kernel does not expose. **Limitation (stated in the README):** the flags show what the kernel reports as usable, not everything the silicon supports. A feature switched off in the BIOS (the maintainer has virtualisation disabled, so `svm` is missing although the CPU has it), cleared by the kernel, or masked by a hypervisor will not appear. The chip tooltips say "not reported by the kernel" for that reason. **Direction (maintainer, 2026-12-24):** later decode CPUID directly, following AMD's CPUID documentation, which is consistent across their CPUs, and show both views (what the CPU has and what the kernel reports). Until then the kernel-based pane is functional and labelled as such. Open: vulnerability and mitigation status (`/sys/devices/system/cpu/vulnerabilities`), Intel codenames, checking the codename table against more CPUs, and a `zenf cpu` CLI output.
- [~] **SMU reader** (written 2026-12-26, **not yet built or run**): `smu.rs` has layouts as data keyed by version and table size (Vermeer `0x00380805`, 2288 bytes: PPT, TDC and EDC with their limits) and `smu::detect` gives Missing, Unsupported or Supported. `Monitor::start_with_smu` starts a `zenf-smu` reader thread that keeps `pm_table` open and averages 4 reads 2 ms apart per sample, at most every 100 ms. An unknown version shows "Unsupported PM table" on the Power pane. Unmeasured: the load of the 4 reads per sample on the SMU, and the app's own CPU use with the thread running.
- [~] **Power pane, first slice** (written 2026-12-26, **not yet built or run, not seen in either style**): "Package limits" group with PPT and TDC as `LevelBar` rows (value against the live limit, or the highest value seen when the BIOS sets none; min, mean and max in the tooltip). PPT, TDC and EDC bars use the limits from the PM table and widen to the highest value seen when a value exceeds its limit. EDC reads field `0x024` by the maintainer's decision (2026-12-26). Still to do from §5.6: package, core and SoC power, voltages, memory clocks, the per-core table and the clock-source setting.
- [~] **CPU frequency block on the Power pane** (written 2026-12-26, revised after the first look; **not yet built or run, not seen in either style**): the Power pane has, top to bottom, "CPU package power", "CPU frequency" (Rank, Core, Current, Mean, Max in MHz per physical core) and "CPU core power" (collapsed; Current shows power and voltage, then Mean, Max, Mean V, Max V). A State column (2026-12-27) shows each core's dominant C-state from the PM table as an icon: active (C0), idle (CC1) or sleep (CC6). The Min columns are gone from the display but the minimum is still kept (Reset clears it). All the PM table values come from the one `zenf-smu` thread, one sample per interval. The clock is the SMU effective clock (`0x430`, GHz in the table) when the PM table is supported and the core ids are 0 to n-1 (slot `i` is `core_id` `i`, verified on the 5950X only); otherwise the kernel's `cpuinfo_avg_freq`, read by a `zenf-cpufreq` thread that only runs in that case. The Rank column shows `acpi_cppc/highest_perf` of each core's first logical CPU (`zenf-core::cores`) with a filled yellow star (top eighth of the cores, at least one, ties included) or an outlined one (the next two cores, more only when tied). The star fraction and the count of two are choices, not firmware facts: on the 5950X they mark cores 2 and 7 (star) and 0 and 6 (dot). Not included: temperatures (the table has per-core values at `0x330`, not yet shown), collapsing identical per-core rows, the clock-source setting and the comparison columns (§5.6).
- [~] **Extra temperature and fan sensors** (written 2026-12-26, **not yet built or run**): `hwmon::Kind::Fan`, discovery skips sensors that fail to read and fans that read 0 RPM at start. `monitor.rs` splits chips into groups by chip name and label: Liquid cooling (a chip with a "coolant" sensor, all its sensors), Motherboard (labels containing "VRM" or "Chipset", temperatures and fans), Fans (`fan*_input` of `nct6*`, `nct7*`, `it87*`). They appear as extra tables on the Temperatures pane; only temperatures are coloured. Limitation: a fan stopped at start-up stays hidden until the app restarts.
- **EDC (2026-12-26):** the table has no measured EDC. Field `0x024` read 114.6 to 120.0 A against a 120 A limit, and the bar built on it sat high compared with `monitor_cpu.py`. The Power pane now shows the same estimate as that script: the field × the physical cores' average C0 residency (`0x470`), not below the TDC. It is an estimate. Not yet compared side by side under load.
- [ ] Granite Ridge: dump tool, capture on the 9600X, write its layout.
- [ ] `zenf snapshot` options: `--format json`, `--samples`, `--interval`.
- **Sampling and the mean (2026-12-23):** the interval setting controls how often sensors are sampled, and the current value, minimum and maximum are updated on every sample, so they follow the display refresh and catch short spikes. Only the mean (the Welford running mean) is floored: a sample is added to it at most once a second (`MEAN_INTERVAL` in `monitor.rs`), and straight after a reset. `Stats::record` handles current, min and max; `Stats::add_to_mean` handles the mean. `Monitor::start_with` takes an explicit mean interval (zero adds every sample); the CLI snapshot and the reset test use that. Expectation, not measured: the mean calculation is a division per sensor and the reader thread used under 0.005% of a core even at 0.1 s, so this is **not expected to reduce CPU measurably**; the cost that grows with a faster interval is the GTK redraw of the live values (about 0.7 ms per refresh, 0.15% at 1 s and 0.75% at 0.1 s). The only visible effect is that the mean is an average of 1 Hz samples whatever the interval. **Measured after the change** (same method as above, 20 s samples): 1.0 s gave 0.10% CPU, 7.2 wakeups/s, PSS 34.6 MB; 0.1 s gave 0.80% CPU, 54.4 wakeups/s, PSS 34.7 MB, against 0.15% / 0.75% before. That is within run-to-run noise, so flooring the mean did not change CPU or memory, as expected; the reader thread still shows 0.00% at both rates and all the CPU is the GTK main thread redrawing.
- **Display decision (2026-12-23):** one table per kind of device, created from what is detected (CPU first; later motherboard, fans, AIO and so on), not one table per sensor. The `SensorTable` widget is flat for now. Whether a table such as CPU gets an expandable device tree (k10temp and the SMU sensors together) is deferred until the SMU data arrives. Groups are mapped from hwmon chip names in `monitor.rs` (`group_for_chip`); chips without a group are not monitored yet.
- **Done when**: GUI and CLI reproduce the `monitor_cpu` data on the 5950X, and the CLI runs on the 9600X.

Phases 3 to 8 were reorganised on 2026-12-26 around the maintainer's feature list, cheapest first: read-only views, then tools that need no root, then privileged features, then advanced tuning.

### Phase 3 — Sensors everywhere, read-only quick wins
- Generic hwmon discovery for every kind (temp, fan, in, curr, power, energy, humidity) with labels and units; stale marking and read-latency diagnostics; one reader thread per chip already exists.
- **Sensor settings page:** show or hide each detected sensor, custom labels for chips and sensors (stored in GSettings or a small config file).
- **Processor Info:** preferred-core ranking per core from `acpi_cppc/highest_perf` (no root): a filled star for the best-ranked cores, an outlined star for the next tier. Boost ceiling (`cpuinfo_max_freq`), shown as an override when it can be identified (§5.6).
- **Done when**: every hwmon sensor on the dev machine can be shown, hidden and renamed, and a deliberately slow chip does not delay the others.

### Phase 4 — History, graphs, export, reports
- Opt-in ring buffers (default off, startup option), custom chart widget with hover, multi-series.
- Parquet/CSV export (GUI and CLI), Markdown/HTML report with d3.
- **Done when**: idle overhead with history off is unchanged from Phase 3, and one-hour history on stays within the memory budget.

### Phase 5 — Built-in profiling tools (no root)
The tuning scripts in `docs/reference/tuning/` become features; their README lists the ideas to carry over (work per MHz, MHz per watt, coolant gating). Lessons that must carry over: wait for the coolant to return to a start temperature, discard the first seconds, repeat runs and report the spread, change one setting at a time, and **report work done next to clocks**.
- **Core profiler:** pins a `nop` loop to one core at a time and records the SMU effective and requested clocks, voltage, power and temperature, next to the kernel's preferred-core ranking (star/dot). Its purpose is to inform per-core Curve Optimizer offsets.
- **All-core benchmark:** a built-in load in two modes, compute (dense maths with result verification, like stress-ng `matrixprod --verify`) and mix (cache, stream and memcpy). Reports min/avg/max clock, work done and work per MHz, PPT/TDC/EDC against their limits with time at limit, Tctl, CCD, VRM and coolant temperatures. Uses `stress-ng` when installed or an internal load.
- **Saved runs and comparison:** each run is stored with the system state (BIOS, SMU firmware, limits, memory clocks), and two runs can be compared side by side. Builds on Phase 4.
- **Done when**: the 5950X's single-core table and the 180 W all-core result from 2026-12-25 can be reproduced in the app within the run-to-run noise.

### Phase 6 — More sensors
- NVMe, GPU (AMD/NVIDIA via hwmon/`nvidia-smi`-free paths where possible), RAPL/energy counters. GPU is deliberately later.

### Phase 7 — Privileged features (`zenf-helper` + polkit, §7)
- Build `zenf-helper` with typed, validated commands and the GNOME polkit prompt; decide the optional unlocked mode (§7).
- **Curve Optimizer pane** (lazy): reads the per-core offsets on open (prompt), shows them per core with the profiler's ranking; writes per core and all-core with read-back and reset.
- **PBO limits** in the Power pane become editable: PPT/TDC/EDC writes with PM table read-back, bounds, and "restore BIOS values".
- **Boost override display**, if it can be read from the SMU.
- **Done when**: Curve Optimizer and PBO limits can be read and changed on the 5950X with a prompt each time, and every change is verified and revertible.

### Phase 8 — Advanced tuning
- **Auto-sweep of PBO limits:** steps PPT, TDC or EDC, runs the all-core benchmark at each step with coolant gating, and finds the knee and the throttling point (like `sweep_ppt.sh`).
- **Guided Curve Optimizer:** combines the profiler, stability tests per core (light and idle loads, where undervolts fail) and suggested offsets.
- **V/F curve mapping:** compare the stock voltage/frequency curve with the tuned one. Needs research: a deterministic way to hold a chosen frequency (stepped load or direct SMU control), or a way to query the curve from the CPU.
- **Curve Shaper pane** for the Zen generations that have it: like the Curve Optimizer pane, with a 3D chart of the curve by phase and frequency.
- **Done when**: an auto-sweep on the 5950X finds the 170 to 180 W knee and the EDC throttling point found by hand on 2026-12-25.

### Documentation track (any time)
- **Ryzen tuning guide** in the repository wiki: what PBO limits, Curve Optimizer, Curve Shaper and the boost override do, how to measure, and the pitfalls (clock is not work, coolant settling, one change at a time). Start from `docs/reference/tuning/5950X-X570I-tuning.md`.

## 10. Performance budget and how we measure it

Targets (to confirm by measurement, not yet measured):
- Window visible at 1 s interval: under 1% of one core on average.
- Window hidden: near-idle (under 0.2%), and no UI wakeups.
- Memory: judge by **PSS and private (anonymous) memory**, not RSS. RSS counts shared library pages in full, so it overstates the cost.
- Total wakeups per second roughly equal to the number of reader threads plus one UI timer while visible.

**Measured on the Phase 0 hello-world window** (GTK 4.24, Wayland, AMD GPU, Docker-built release binary):

| GSK renderer | RSS | Private (anon) | PSS | libLLVM mapped |
|---|---|---|---|---|
| default (Vulkan) | 110 MB | 16 MB | 25 MB | 42 MB |
| `ngl` (OpenGL) | 194 MB | 89 MB | 98 MB | 45 MB |
| `cairo` (software) | 56 MB | 10 MB | 14 MB | none |

**Phase 1 UI shell** (sidebar, five panes incl. About with the rendered logo, window idle and visible, 15 s sample):

| GSK renderer | RSS | Private (anon) | PSS | Threads | Startup CPU | Idle CPU | Idle wakeups |
|---|---|---|---|---|---|---|---|
| default (Vulkan) | 121 MB | 20 MB | 31 MB | 19 | 0.25 s | 0.07% | 3.6/s |
| `cairo` | 67 MB | 14 MB | 20 MB | 13 | 0.21 s | 0.00% | 0.0/s |

Compared with the hello-world window the shell adds about 4 MB of private memory and 6 MB of PSS (all five panes are built at startup). Idle CPU and wakeups vary between runs (the default renderer showed 3.6 wakeups/s in the first sample and 0.1/s in a repeat), so at this scale treat them as noise and only trust memory and the thread count.

**Rust vs the Python prototype** (same machine, same script, same UI scope, no data collection in either, window idle for 15 s after a 5 s settle):

| App | Renderer | RSS | Private (anon) | PSS | Threads | Startup CPU | Idle CPU | Wakeups |
|---|---|---|---|---|---|---|---|---|
| Rust | default | 121 MB | 20 MB | 34 MB | 18 | 0.25 s | 0.00% | 0.1/s |
| Python | default | 143 MB | 33 MB | 50 MB | 15 | 0.33 s | 0.00% | 0.1/s |
| Rust | `cairo` | 67 MB | 14 MB | 21 MB | 14 | 0.22 s | 0.00% | 0.0/s |
| Python | `cairo` | 89 MB | 27 MB | 37 MB | 9 | 0.27 s | 0.13% | 7.3/s |

- Rust uses roughly a third less PSS (34 vs 50 MB) and 40% less private memory (20 vs 33 MB) with the default renderer. With `cairo` the gaps are 43% (PSS) and 49% (private).
- Run-to-run variation is a few MB of PSS (Rust default measured 31 MB and 34 MB in two runs), so small differences should not be over-read.
- The Python process carries its interpreter and `librsvg` (about 3 MB PSS) on top of the shared GTK stack. The Python gap is also likely to widen once data collection arrives (numpy and friends), while the Rust app has no such runtime.
- The Python app's `cairo` idle wakeups (7.3/s) were not investigated.

**Phase 2: k10temp temperatures** (window visible on the Temperatures pane, default renderer, release build, 20 s samples, per-thread CPU and context switches from `/proc`):

| Refresh interval | RSS | Private | PSS | Threads | Total CPU | Wakeups |
|---|---|---|---|---|---|---|
| 1.0 s (default) | 118 MB | 18.8 MB | 34.2 MB | 19 | 0.15% | 7.4/s |
| 0.1 s (10x faster) | 118 MB | 18.8 MB | 34.3 MB | 16 | 0.75% | 54.6/s |

- Memory is unchanged from the Phase 1 shell with the tray (PSS 34.1 MB, private 18.7 MB): the temperatures cost no measurable memory, and 10x faster polling costs none either.
- The `zenf-k10temp` reader thread uses less than 0.005% of a core even at 0.1 s (three `pread`s of about 2 µs each per tick). At 1 s it wakes once a second.
- Nearly all the CPU is the GTK main thread redrawing: about 0.15% at 1 s, 0.75% at 0.1 s, roughly 0.7 ms of CPU per refresh. The default of 1 s is cheap.
- At 1 s the 7.4 wakeups/s split as: main thread 4.3 (the refresh timer plus GTK frame callbacks while values change), the `blocking-1` thread 2.0, the reader 1.0.
- **`blocking-1` observation.** That thread belongs to the `blocking` pool used by `ksni`/`zbus`. `strace` shows it waiting on a futex with a 500 ms timeout in a loop, so it wakes twice a second even when idle. It costs no measurable CPU, but it is a steady wakeup caused by the tray library; add it to the tray cost review below.
- **Hidden in the tray** was not measured at first (there is no way to hide the window from outside the app). It has since been measured by closing the window by hand; see the table below.

**Phase 2: separate sampling and display refresh intervals** (2026-12-23; release build, default renderer, Temperatures pane, isolated keyfile settings; CPU from `/proc/<pid>/task/*/stat`, which counts in 10 ms ticks; one run per row, so treat small differences as noise):

| Sampling / refresh | Window | Sample window | Total CPU | Wakeups/s | PSS | Private |
|---|---|---|---|---|---|---|
| 1.0 s / 1.0 s | visible | 20 s | 0.10% | 7.3 | 32.4 MB | 19.9 MB |
| 0.1 s / 0.1 s (old coupled behaviour) | visible | 20 s | 0.70% | 53.8 | 32.3 MB | 19.9 MB |
| 0.1 s / 1.0 s | visible | 20 s | 0.10% | 16.5 | 32.3 MB | 19.9 MB |
| 0.1 s / 1.0 s | hidden in tray | 20 s | 0.00% | 12.3 | 32.4 MB | 20.0 MB |
| 0.1 s / 5.0 s | visible | 60 s | 0.05% | 13.0 | 32.3 MB | 19.8 MB |

- Drawing is the dominant cost. Sampling 10x faster (1.0 s to 0.1 s) added no measurable CPU: the `zenf-k10temp` reader rounds to 0.00 s in 20 s and costs only about 9 extra wakeups/s. Redrawing at 0.1 s instead of 1.0 s cost 7x more CPU (0.70% vs 0.10%).
- Hidden in the tray, the main thread stops (no refresh timer, no frame callbacks) and the total is under the 10 ms tick resolution. Only the reader (10 wakeups/s at 0.1 s) and the `blocking-1` tray thread (2/s) remain. Memory does not drop when hidden.
- The 5.0 s refresh row used a 60 s window for finer resolution: main thread 2 ticks (0.033%), reader 1 tick (0.017%). The 1 tick of reader CPU is the first non-zero reading for that thread, so the true reader cost is somewhere between 0 and about 0.02%.
- Memory does not depend on either interval.

- About 96 MB of the default RSS is shared file-backed pages (`libLLVM` 42 MB, GTK, Mesa Vulkan drivers, fonts), not memory owned by our code. The default renderer probes every Vulkan driver, which pulls in LLVM. On the dev machine `gnome-shell` already maps `libLLVM`, `libgallium` and `libgtk-4`, so those pages are largely resident anyway.
- **Decision**: keep GTK's default GPU renderer (Vulkan). The extra cost over software rendering is roughly 11 MB of PSS and the app's own private memory stays around 16 MB. Avoid the `ngl` renderer, which was the worst on memory (89 MB private).
- The renderer can already be overridden with `GSK_RENDERER`, so no code is needed for a user who wants `cairo`.
- Still to do: measure CPU time and wakeups for the Phase 4 chart workload under the default renderer and `cairo` (many series, hover at display refresh rate), and revisit if software rendering turns out cheaper.
- The renderer is chosen per process at startup and loaded libraries stay mapped, so a GTK process in the tray keeps a floor of tens of MB of PSS. A GTK-free tray/collector process (the deferred daemon split in §2) remains an option if that floor becomes a problem.

How we check:
- `pidstat`, `perf stat`, and `powertop` for CPU and wakeups; `/proc/<pid>/smaps_rollup` for memory.
- A `--bench` flag that reports per-device read latency and loop overhead, replacing the manual cProfile runs.
- Compare Phase N against Phase N-1 before moving on, so regressions are caught early.

## 11. Risks and open questions

**Risks**
- Slow or hanging hwmon drivers: mitigated by per-device threads, stale marking, and not joining threads on exit.
- Layouts are firmware-version-specific: unknown table versions must degrade to "unsupported" with a raw dump, never guess.
- `pm_table` reads each trigger an SMU refresh, and other tools polling at the same time add load. Enforce a minimum interval.
- Curve Optimizer SMU commands are not in the `ryzen_smu` docs. On the 5950X the read (MP1 `0x48`) is verified; the write (MP1 `0x35`, from ZenStates-Core and a 5800X3D script) is not yet tested through Zen Focus, and other generations use other IDs (Granite Ridge reads with RSMU `0xD5`). See §7.
- Tray support depends on the desktop. Mitigated by the quit-on-close fallback.
- Licensing: `ryzen_smu` is GPL, and we only read it through sysfs (no linking). Layouts come from our own dumps. Before copying any offset table from another project, check its licence.

**Settled**
- Unprivileged reads rely on the driver's file modes (your commit), contributed upstream. No udev rule or group needed. Details and caveats in §7.1.
- Upstream `amkillam/ryzen_smu` via DKMS is a hard requirement; no alternate or forked module is shipped.
- Min/Max/Mean/Current always update. Start/Pause controls history/graph/sample recording only. Reset clears all metrics and history.
- Run in background is on by default, with a setting to turn it off.
- Licence: MIT for now.
- Ubuntu 24.04: not targeted for now.

**Still open**
1. **Licence revisit**: MIT versus GPL-compatible choices, once it is clearer whether any `ryzen_smu`-derived material is included. Also decide how to handle the bundled Yaru icons (CC-BY-SA-4.0): keep them as separately licensed assets with the notice (current approach), or replace them with CC0 icons (for example the GNOME Icon Library) or our own.
2. **Upstream PR scope**: send the file-mode change as is, or narrowed to read-only attributes / behind a module parameter (§7.1)?
3. **`zenf gui` convenience command**: optionally let `zenf gui` launch `zenf-ui` as an external subcommand (like `git foo`), so the CLI stays GTK-free. Not required.

**Review later** (decided during the 2026-12-23 code review; revisit before the first release)
- **Tray cost.** `ksni` is kept. It brings about 62 extra crates (the `zbus` D-Bus stack and an async runtime) and measured about +2 MB PSS and 3 to 5 extra threads (PSS 35.9 vs 33.9 MB, 23 vs 18 threads, with the window idle). Its `blocking-1` thread also wakes every 500 ms even when idle (about 2 wakeups/s, no measurable CPU). The release binary is 5.7 MB. Alternatives if it becomes a problem: hand-roll the StatusNotifierItem and dbusmenu interfaces on GIO (no new crates, roughly 250+ lines to maintain), or put the tray behind a cargo feature.
- **Minimum GTK / libadwaita versions.** The Cargo features require GTK 4.22 and libadwaita 1.9 at build time. **The GTK 4.22 requirement is arbitrary and trivial: the only thing that needs it at runtime is the About page logo, which uses `gtk::Svg` (new in 4.22).** Everything else in the app only uses APIs up to about GTK 4.12 and libadwaita 1.5. If we decide to simplify the logo, the option is a static SVG with a predetermined accent colour (see "If the logo is ever simplified" below), and the floor would drop to roughly GTK 4.12 and earlier Ubuntu releases (including 24.04, which has GTK 4.14 and libadwaita 1.5) become possible, after also lowering the `v4_22` / `v1_9` Cargo features. Decide whether to lower them for portability (Fedora, Ubuntu 24.04) or keep the cutting-edge floor.
- **About logo rendering.** Done: the logo is a native `gtk::Svg` with symbolic colours, so there is no `librsvg2-common` or other SVG package dependency, and it recolours live with the theme and accent. See the research result below.

**Research result: native GTK SVG for the logo (`GtkSvg`, GTK 4.22+)**
- `GtkSvg` is new in GTK 4.22 and is bound in gtk4-rs 0.11 (`gtk::Svg`, behind the `v4_22` feature we already enable).
- A path takes a symbolic colour with `fill="url(#gpa:foreground)"` or `fill="url(#gpa:accent)"` (ordinary `fill` attribute, no XML namespace; the form `fill="url(#gpa:accent) #rrggbb"` adds a fallback for other viewers). The 4.22.0 and 4.22.2 sources contain this support. The `gpa:fill` attribute form needs the namespace `http://www.gtk.org/grappa`.
- Prototype on the dev machine (GTK 4.24.1): rendering the real logo with `foreground` for the `fg*` paths and `accent` for the `bg*` paths gave white text with the system accent on dark and dark text on light. In a real libadwaita window the logo recoloured itself when the colour scheme was switched at runtime, with no code from us, and followed the system accent (orange).
- What it changes compared with the earlier pixbuf version: no pixbuf step, no `<style>` injection, no `theme_color` helper, no `librsvg2-common` runtime dependency, and live recolouring on theme and accent changes (the pixbuf version only recoloured at startup). The code shrinks to loading the SVG resource and showing it in a `gtk::Image`.
- Caveats: only verified at runtime on GTK 4.24.1 (4.22.2 verified by reading its source, not by running it); it makes GTK 4.22 a hard runtime requirement for the logo; `GtkSvg` parses a subset of SVG and drops what it cannot handle; the sizing of a paintable inside `gtk::Image` differs from `gtk::Picture`, so the logo size needs a visual check. The user stylesheet API (`gtk::Svg::set_stylesheet`) arrives only in GTK 4.24, so it is not usable on Ubuntu 26.04.

**Measured effect of the switch** (same machine, window idle, release build with the tray, single runs so expect a few MB of noise): PSS 35.9 to 34.1 MB, private memory 19.7 to 18.7 MB, RSS 124.8 to 120.5 MB, threads 23 to 17, binary 5704 to 5664 KB. `librsvg` is no longer mapped in the process. `libgdk_pixbuf` still is, because GTK 4 itself links it, and the `gdk-pixbuf` crate stays in `Cargo.lock` through `gtk4`. Our code no longer references pixbuf or rsvg at all.

**Status: implemented and confirmed working 2026-12-23** (`make fmt`, `make check`, `make build`, `make run` all pass and the About page looks right). The logo SVG now carries `fill="url(#gpa:foreground) #2d2d2d"` on `fg1`-`fg6` and `fill="url(#gpa:accent) #ff7800"` on `bg1`-`bg3` (the colours after the `url(...)` are fallbacks for other SVG viewers). `themed_logo()` in `crates/zenf-ui/src/panes/about.rs` is now a `gtk::Image` showing a `gtk::Svg` loaded from the resource, with `pixel_size(192)` and the CSS class `zenf-logo`. Removed: the pixbuf rendering, the `<style>` injection, `theme_color()`, the `gdk`/`gdk_pixbuf`/`gio`/`glib` imports in that file, and the two `.cc_*` CSS rules at the end of `application.css`.

**Accent colour fix.** GTK's default icon palette maps the symbolic `accent` colour to `@accent_color` (`gtk/gtkcsspalettevalue.c`), which libadwaita lightens on dark themes, so the first version looked washed out in dark mode (measured `#ff9c5b` on dark, `#b62200` on light, for the orange system accent). The `.zenf-logo` rule in `application.css` sets `-gtk-icon-palette: ... accent @accent_bg_color`, the saturated colour the Python app used. Measured with the override: `#ed5b00` in both light and dark, equal to the system accent (`rgb(237,91,0)`). To revert the fix only, delete that rule and the class on the logo.

**If the logo is ever simplified.** Decision (2026-12-23): no pixbuf or `librsvg` fallback will be kept, because avoiding extra apt package dependencies is a win in itself. The only change we would consider is a static SVG with a predetermined accent colour, instead of the symbolic theme and accent colours. **[verify]** whether a static SVG can be shown on GTK older than 4.22 without an extra SVG loader package; if it cannot, the GTK floor would not drop either.

## 12. Mapping from the Python prototype

| Python | Rust |
|---|---|
| `ui/application.py`, `application_window.py` | `zenf-ui` app + window, GSettings binding |
| `ui/sidebar_pane.py`, `content_pane.py` | `NavigationSplitView` sidebar/content widgets |
| `ui/settings_pane.py`, `config/` | Preferences page + GSettings schema |
| `ui/about_pane.py`, `constructors/list_box.py` | About page, reusable row builders |
| `data/k10temp.py`, `hwmon_discover.py`, `sensors.py` | `zenf-core` providers, hwmon reader, registry |
| `data/metric.py` (`SensorMetric`) | GObject row item in `zenf-ui`, plain struct in `zenf-core` |
| `utils/cpu_id.py`, `proc/` | `zenf-core::cpuinfo` (`/proc/cpuinfo` and sysfs) |
| `scripts/monitor_cpu.py` (ryzen_smu) | PM table layout + `zenf-core` SMU provider + CLI output |
| `utils/sensors.py` (libsensors ctypes) | not needed; sysfs is read directly |
