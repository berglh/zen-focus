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
- **The repo is not a git repository yet.** Offer `git init` and an initial commit (include `Cargo.lock`;
  `target/` and `data/schemas/gschemas.compiled` are ignored). Commits need the Co-authored-by trailer.
- Footer Start button is inert (Reset resets the temperature statistics); `--background` and start on login are not built.

Module map (`crates/zenf-ui/src`): `application.rs` (startup, assets, actions, monitor, tray, close handling),
`window.rs` (geometry bindings, colour scheme action), `config.rs` (GSettings), `sidebar.rs`, `content.rs`,
`panes/*` (one per pane, `Pane` trait; `temperature.rs` is the first with live data), `sensor_table.rs` (reusable
table widget: `SensorRow` GObject + `ColumnView`, cells bound with `GtkExpression`), `constructors/list_box.rs`
(row helpers), `tray.rs` (ksni). Core (`crates/zenf-core/src`): `stats.rs`, `hwmon.rs` (discovery, parsing, test
fake tree), `monitor.rs` (reader thread per device, snapshot, reset, interval). `zenf` prints a temperature snapshot.
Resources are bundled with GResource (`resources/zenf.gresource.xml`); the schema is in `data/schemas`.

**Temperature slice (2026-12-23) is written but NOT yet compiled or run.** Run `make fmt && make check && make test
&& make build`, fix any compile errors (the gtk-rs calls were written from docs, e.g. `PropertyExpression`,
`glib::Properties` derive, `ColumnView`), then `make run-cli` and `make run`. Expect Tctl, Tccd1 and Tccd2 on the
5950X. A `.new` file was created by mistake twice again this session; always use `edit` on existing files.

## Next steps

**Start the next session with this (requested by the maintainer, 2026-12-23): separate the sampling interval from
the draw interval.** Today one `interval` setting drives both the reader thread and the UI refresh timer. The aim is
fine-grained sampling (current, min and max already follow every sample; the mean is floored at 1 s by
`MEAN_INTERVAL`) with less impact on drawing. Measured: the reader costs under 0.005% of a core even at 0.1 s,
while each redraw costs about 0.7 ms of CPU (0.10 to 0.15% at 1 s, about 0.8% at 0.1 s), so only the redraw needs
slowing down. **Decision (maintainer, 2026-12-23): make the draw interval a user setting** rather than a fixed cap,
so the user chooses. Keep the sampling interval as its own setting and add a separate display refresh interval, and
**explain in the settings UI that a faster display refresh increases the app's overhead** (give the measured cost,
about 0.7 ms of CPU per redraw, so roughly 0.1% of a core at 1 s and 0.8% at 0.1 s). Still to settle: the default and
range of the new setting, what the "Current" column shows at the draw rate, and whether to skip redraws when no
value changed. Touch points: `config`/`data/schemas` (new key), `settings.rs` (new row and the overhead wording),
`panes/temperature.rs` (`Refresher` uses the `interval` setting for the timer), `application.rs` (monitor interval).
Note that an earlier version of this session capped only the draw at 1 s and was reverted at the maintainer's
request while the mean floor was designed; this task is the maintainer's follow-up, so confirm the exact intent.

**Also on the agenda for the next session (requested 2026-12-23):**

- **Colour the temperature values.** First research what other apps do (HWiNFO, HWMonitor, Ryzen Master, psensor,
  btop and GNOME monitors: colour bands, gradients, thresholds, which limits they scale to). Idea: use the CPU's
  maximum temperature (from CPUID or the SMU) to scale the colours. Known facts: `k10temp` on the 5950X exposes no
  `temp*_max` or `temp*_crit` (only Tctl, Tccd1, Tccd2), while the Vermeer PM table has a thermal limit at
  offset `0x010` (90.0 on the dump). Make it an **option**, possibly for performance reasons: colouring means
  restyling cells on refresh, so consider toggling a CSS class only when a value crosses a band, and measure the
  cost before choosing the default. Decide thresholds, whether bands are theme-aware (accent/warning/error colours
  or fixed), and what happens when no limit is known.
- **Desktop (launcher) icon colours.** The launcher icon should use white and grey like the About page logo, with the
  orange accent hardcoded (not the system accent). Today `data/icons/hicolor/scalable/apps/com.github.berglh.zen-focus.svg`
  (copied from the Python `zen-focus-logo.svg`) has black fills on the non-accent shapes, which nearly vanish on a dark
  launcher. Keep the symbolic tray icon as it is. After changing the icon, run `make install-dev` (it refreshes the
  icon cache, which GNOME otherwise trusts when stale) and check the launcher, Activities and the dock on both
  light and dark themes.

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
