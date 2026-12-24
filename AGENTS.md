# Working notes for Zen Focus (Rust)

Read this first, then `docs/PLAN.md` (roadmap, decisions, measurements) and `README.md`.
This file holds the working context that the plan does not: how to work with the maintainer,
environment facts, pitfalls already hit, and the exact state of the code.

## What this is

Rust rewrite of the Python GTK4 prototype at `/home/berg/Studio/Code/Projects/github/zen-focus-py`
(an "HWMonitor for Ryzen on Linux"). GTK4 + libadwaita, native Ubuntu/GNOME look, live metrics from the
`ryzen_smu` kernel module (upstream https://github.com/amkillam/ryzen_smu, via DKMS), `k10temp` and other
`hwmon` chips. Minimal overhead is a hard goal. Workspace crates: `zenf-core` (GTK-free), `zenf-cli`
(binary `zenf`), `zenf-ui` (binary `zenf-ui`). Licence MIT (to be discussed later).

## How to work with the maintainer

- **Docker needs sudo on their machine and they run it themselves.** Do not run docker. Give the exact
  `make` commands and ask for the output (usually only the error lines are needed).
- You can run host-side commands (reading `/proc`, `gdbus`, the built binaries with `timeout`, `make install-dev`).
- Prefer evidence to assumptions: they respond well to measurements and to being told what is unverified.
  Say plainly when something was not run or not seen on screen.
- They want the UI to match the Python app (CSS copied verbatim) unless a change is a clear bug fix; list deviations.
- Build is iterative. Keep slices small, runnable and judgeable by eye.
- Update `docs/PLAN.md` (Progress section and phase checklists) when milestones are hit.

## Commands (all from the repo root; `make SUDO= ...` if they join the docker group)

```
make build         # docker: release build + compile data/schemas (needed before run)
make run           # host: zenf-ui with GSETTINGS_SCHEMA_DIR=data/schemas
make run-cli       # host: zenf
make test | check | fmt   # docker; `check` = rustfmt --check + clippy -D warnings
make install-dev   # host, no sudo: desktop file, app icon, tray icon into ~/.local/share, refreshes icon cache
make uninstall-dev
```

## Environment facts

- Host: Ubuntu 26.10, GNOME Shell 51, Wayland, GTK 4.24.1, `ubuntu-appindicators` extension enabled.
  Target platform is Ubuntu 26.04 (GTK 4.22.2, libadwaita 1.9.0); the build image is `ubuntu:26.04`.
  The GTK 4.22 runtime floor is arbitrary and trivial: only the About logo (`gtk::Svg`) needs it. Simplifying
  the logo (static SVG with a fixed accent colour, see PLAN §11) and lowering the `v4_22` / `v1_9` Cargo features would allow earlier Ubuntu.
  No Rust or GTK dev packages on the host; everything compiles in Docker, runs on the host.
- Desktop CPU: Ryzen 9 5950X (Vermeer, PM table version `0x00380805`). Their second machine, a server, is a
  Ryzen 9600X (Granite Ridge, family 0x1A model 0x44), which `ryzen_smu` supports. GPU: Radeon RX 9070-series (Navi 48).
- Crates pinned: gtk4 0.11, libadwaita 0.9 (features `v4_22`, `v1_9`), ksni 0.3.9 (`async-io` + `blocking`),
  Rust >= 1.92 (rustup stable in the image).
- Same application ID (`com.github.berglh.zen-focus`) and GSettings schema ids/paths as the Python app, so
  the two apps share dconf values and **cannot run at the same time** (the second just activates the first).

## State of the code (end of this session)

- Phase 0 done except CI. Phase 1 mostly done. Phases 2-7 not started. See the Progress section of the plan.
- All edits up to the end of the 2026-12-23 code review are built and confirmed by the maintainer: `make fmt`,
  `make check` (rustfmt + clippy with `-D warnings`) and `make build` pass, and the app runs and looks right
  (bundled `zenf-*-symbolic` icons from Yaru, CC-BY-SA-4.0, see `crates/zenf-ui/resources/icons/NOTICE.md`;
  `gtk::Svg` logo; `add_prefix` sidebar icons). Not explicitly checked yet: icon theme switching in Tweaks.
- There are no tests yet.
- The repo is under git (`Initial Commit`, then `feat: Added display refresh interval setting and CSS changes`). The launcher icon change and these doc updates are uncommitted. Commits need the Co-authored-by trailer.
- Footer Start button is inert (Reset resets the temperature statistics); `--background` and start on login are not built.

Module map (`crates/zenf-ui/src`): `application.rs` (startup, assets, actions, monitor, tray, close handling),
`window.rs` (geometry bindings, colour scheme action), `config.rs` (GSettings and the typed key constants),
`sidebar.rs`, `content.rs`, `panes/*` (one per pane, `Pane` trait: temperature, power, processor, settings, about),
`sensor_table.rs` (the live table: `SensorRow` GObject + `ColumnView`, cells bound with `GtkExpression`, colour
bands applied only when a value changes band), `constructors/list_box.rs` (the reusable info list, see below),
`tray.rs` (ksni). Core (`crates/zenf-core/src`): `stats.rs`, `hwmon.rs` (discovery, parsing, test fake tree),
`monitor.rs` (reader thread per device, snapshot, reset, interval), `cpuinfo/` (`mod.rs` parsing and reading,
`cache.rs`, `architecture.rs` the AMD codename table, `features.rs` the flag catalogue), `thermal.rs` (colour
bands), `smu.rs` (values read from the `ryzen_smu` PM table), `testutil.rs` (`TempDir` for tests). `zenf` prints a
temperature snapshot. Resources are bundled with GResource (`resources/zenf.gresource.xml`); the schema is in
`data/schemas`.

**Conventions (decided 2026-12-24):**
- **GSettings keys are constants, never string literals.** Use `settings_key::*` and `window_key::*` from
  `config.rs`. GSettings aborts the process on a key that is not in the schema, so a typo is a crash at runtime. When
  you add a key to the schema, add its constant too; the test in `config.rs` checks every constant against the schema.
- **Lists of rows use `constructors/list_box.rs`** (`InfoRow`, `info_group`, `info_list`, `info_expander`), not hand-built
  `ListBox` code. The list is a libadwaita `boxed-list`; the box around the feature chips is a libadwaita `.card`.
- **Colours, separators, corners and shadows come from libadwaita, not from our CSS** (decided 2026-12-24, after the
  Python-era design failed in one style or the other: a fixed overlay colour and a 1px margin as the separator were
  invisible in the light style and doubled up with libadwaita's own separator in the dark style). Do not set row
  backgrounds, borders, radii or separators; use `.boxed-list`, `.card` and the variables (`--card-bg-color`,
  `--card-shade-color`, `--sidebar-bg-color`, ...). Avoid the GTK3 compatibility colours (`@theme_selected_fg_color`,
  `@theme_fg_color`, `@headerbar_bg_color` as a stand-in for the sidebar): use the named colour that says what it is
  (`@sidebar_bg_color`, `@accent_bg_color`) or `currentColor`. Check every visual change in both the light and dark style.
  Our own classes add only small tints and sizes (`.feature-chip`, `.feature-card`, `.temp-*`); new classes are
  kebab-case. Text styles come from libadwaita classes (`dim-label`, `caption`, `heading`), not from our CSS. **Scope selectors to our own classes.** A structural selector like `toolbarview list` matches every list in
  every page, which once gave all content lists the window background and extra padding.
- **Follow GNOME Settings** (`gnome-control-center`) for how things look and are built. It is plain libadwaita: its
  `shell/style.css` has no rules for row titles, groups or lists, and the Ubuntu delta
  (`debian/patches/series` on the `ubuntu/latest` branch of `salsa.debian.org/gnome-team/gnome-control-center`) has no
  styling patches. Sources: `gitlab.gnome.org/GNOME/gnome-control-center`, `panels/system/about/cc-about-page.blp` (the
  About page: `Adw.PreferencesPage`, groups, `Adw.ActionRow` with the `property` style class) and `shell/cc-panel-list.blp`
  (the sidebar: a `ListBox` with the `navigation-sidebar` class). Our CSS is read at a higher priority than libadwaita's, so
  any rule of ours on a libadwaita widget overrides it whatever the specificity; do not restyle libadwaita widgets.
- **CSS syntax follows GNOME Settings' `shell/style.css`, so a review can compare them side by side:** two-space indent,
  one declaration per line, CSS variables (`var(--accent-bg-color)`, `var(--blue-2)`) and
  `color-mix(in srgb, <colour> N%, transparent)`, not the GTK3 `@names` and `alpha()`. Variables are listed at
  gnome.pages.gitlab.gnome.org/libadwaita/doc/main/css-variables.html.
- **The sidebar is libadwaita's `navigation-sidebar` list**, built like `shell/cc-panel-list.blp` and `cc-panel-list.c` in
  GNOME Settings (an icon and a label in a grid, the separator as a row header). We add only the accent outline on the
  selected row. For a couple of facts (About: Version, Author) use native `adw::ActionRow` with the `property` class, as System > About does.
  For dense screens (Processor Info) and rows with buttons use `list_box.rs` (`InfoRow`): the same style but on one line,
  to keep the pane short: dimmed small title on the left (`dim-label`, `caption`), plain value on the right.
- **Setting descriptions are one concise sentence with no full stop.** The detail goes in the README's Settings table
  (and a help page later). **Sub-pages** (a list of choices, like Appearance) are pushed onto the `adw::NavigationView` in
  `content.rs`, built like GNOME Settings' Alert Sound page (`cc-alert-chooser-page.blp`): header bar, a group of
  `AdwActionRow`s each with a radio `CheckButton` prefix.
- **Unused CSS goes to the "Unused, kept for review" comment at the bottom** of `application.css`, not deleted.
- **Tests that need files use `testutil::TempDir`** (core crate), with a unique name per test.

**Temperature slice and interval split (2026-12-23/24):** built and running, confirmed by the maintainer. The temperature table shows Tctl, Tccd1 and Tccd2 on the 5950X. The sampling interval (`interval`) and the display refresh interval (`refresh-interval`) are separate settings, each with its own Settings row. Profile numbers are in `docs/PLAN.md` §10. Not confirmed yet: the Settings row background change (`.settings-group row` in `application.css`), and the latest `make check` / `make test` after these edits. A `.new` file was created by mistake twice earlier; always use `edit` on existing files.

## Next steps

**Done (2026-12-24):** separate sampling and draw intervals (the draw interval is a user setting, default 1.0 s), and the launcher icon colours (white and grey foreground, `#ff7800` accent). Still open from the interval work: skip redraws when no value changed; the "Current" column shows the latest sample at each redraw.

**On the agenda (requested 2026-12-23):**

- **Colour the temperature values.** First research what other apps do (HWiNFO, HWMonitor, Ryzen Master, psensor,
  btop and GNOME monitors: colour bands, gradients, thresholds, which limits they scale to). Idea: use the CPU's
  maximum temperature (from CPUID or the SMU) to scale the colours. Known facts: `k10temp` on the 5950X exposes no
  `temp*_max` or `temp*_crit` (only Tctl, Tccd1, Tccd2), while the Vermeer PM table has a thermal limit at
  offset `0x010` (90.0 on the dump). Make it an **option**, possibly for performance reasons: colouring means
  restyling cells on refresh, so consider toggling a CSS class only when a value crosses a band, and measure the
  cost before choosing the default. Decide thresholds, whether bands are theme-aware (accent/warning/error colours
  or fixed), and what happens when no limit is known.

- **Processor Info flags are kernel-reported (decided 2026-12-24).** `zenf-core::cpuinfo` reads `/proc/cpuinfo` and sysfs, so a CPU feature that is disabled in the BIOS (the maintainer has virtualisation off, so `svm` is absent) or hidden by the kernel does not show. Keep the "reported by the kernel" wording. The maintainer wants to move to decoding CPUID directly, following AMD's CPUID documentation, later; do not add `raw-cpuid` or `unsafe` before they ask.
0. Code review (2026-12-23) is done and its edits are confirmed; its open items are under "Review later" in
   `docs/PLAN.md` §11. The About logo is a `gtk::Svg` with symbolic colours (plus a `.zenf-logo` CSS rule for the
   saturated accent); no pixbuf fallback will be kept (fewer apt dependencies is a goal).
1. Commit to git (see above).
2. Phase 2: `zenf-core` sensor registry (Welford stats with epoch-based reset), `k10temp` hwmon discovery by
   chip name, `ryzen_smu` `pm_table` reader with TOML layouts (Vermeer offsets are in the plan §3),
   `zenf snapshot`, then wire the Temperatures/Power/Processor panes. Granite Ridge needs idle/load PM table
   dumps captured on the 9600X (`scripts/dump_pm_table.py` in the ryzen_smu repo) to derive its layout.
3. Remaining Phase 1 items are listed in the plan.

## Pitfalls already hit (do not repeat)

- Use the `edit` tool on existing files. Twice a `create` of a new file with a `.new` suffix was made by mistake.
  New files need their parent directory to exist first.
- Makefile recipes need tabs.
- Check APIs against docs.rs for the *pinned* version. The ksni README on GitHub is for master; in 0.3.9 menu item
  callbacks take one argument (`|_|`). Deprecated GTK calls fail `clippy -D warnings`; use `#[allow(deprecated)]` only
  where intentional (ActionRow `icon_name`).
- `&*pane` on `Rc<dyn Pane>` is needed or use `.as_ref()`; plain `&pane` does not compile.
- `glib::clone!` uses the `#[weak]` / `#[strong]` attribute syntax.
- Run searches after edits, not in the same parallel batch (stale results).
- Icons added under `~/.local/share/icons/hicolor` are invisible until `gtk-update-icon-cache -f -t` runs
  (stale `icon-theme.cache`). The Makefile does it.
- Icons named by standard names follow the user's icon theme; keep ours under the `zenf-` prefix.
- `Gdk-WARNING ... gdk_frame_timings_throttling_hint` when re-showing a hidden window is an upstream GTK 4.24.1
  diagnostic (reproduced with a minimal Python app). Harmless; left unfiltered.
- The AppIndicator extension: single click opens the menu after the double-click interval, double-click sends
  `Activate`, middle-click sends `SecondaryActivate`. GNOME Shell denies window introspection to other apps.
- Do not kill processes with `kill $VAR`; use `timeout` for short runs. Same app ID as the Python app: close
  one before running the other.

## Measuring performance (as done in the plan §10)

Judge memory by PSS and private (anonymous) memory, not RSS. Launch the binary, wait 5 s, read
`/proc/<pid>/status`, `smaps_rollup` and context switches, then sample CPU ticks over 15 s idle; repeat with
`GSK_RENDERER=cairo`. The decision recorded in the plan is to keep GTK's default renderer. Idle CPU and wakeups
are noisy at this scale; trust memory and thread counts.

## Changes outside this repo (still in place)

- `/home/berg/Studio/Code/Projects/github/ryzen_smu/scripts/test.py` and `scripts/monitor_cpu.py` have uncommitted
  fixes (version string comparison, codename list matching `smu.h`, divide-by-zero guards, a Vermeer PM table
  layout, file-access check instead of root check). Their `drv.c` already has the world-readable sysfs mode change
  the maintainer wants to propose upstream (consider narrowing it to read-only attributes; see plan §7.1).
- `make install-dev` put files in `~/.local/share/{applications,icons/hicolor}`; `make uninstall-dev` removes them.
- Window and setting values are stored in dconf under `/com/github/berglh/zen-focus/`.
