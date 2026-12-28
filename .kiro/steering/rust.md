---
inclusion: fileMatch
fileMatchPattern: ["**/*.rs", "**/Cargo.toml", "data/schemas/**"]
---
# Rust code

## Workspace
- `zenf-core`: no GTK. `hwmon.rs` (discovery by chip name), `monitor.rs` (one reader thread per device, snapshot,
  reset epoch, live interval), `stats.rs` (Welford), `cores.rs` (physical cores and the preferred-core ranking), `thermal.rs` (colour bands), `curve.rs` (Curve Optimizer offsets, root only, run as `zenf curve read` and `write` through `pkexec`), `smu.rs` (values from the
  `ryzen_smu` PM table), `onewire.rs` (DS18B20 air sensor on a serial port, development aid), `cpuinfo/` (`mod.rs`, `cache.rs`, `architecture.rs` AMD codenames, `features.rs` flag
  catalogue), test-only `testutil.rs`.
- `zenf-cli` (binary `zenf`): no GTK, so it runs on the headless 9600X server.
- `zenf-ui` (binary `zenf-ui`): `application.rs`, `window.rs`, `config.rs`, `content.rs` (navigation view for
  sub-pages), `sidebar.rs`, `sensor_table.rs`, `constructors/list_box.rs`, `tray.rs` (ksni), `panes/*` (`Pane` trait).
  Assets are bundled with GResource (`resources/zenf.gresource.xml`); the schema is in `data/schemas`.
- The UI never reads sysfs. It reads the monitor's snapshot on its own timer, only while a pane is mapped.

## Pinned versions
gtk4 0.11 (`v4_22`), libadwaita 0.9 (`v1_9`), ksni 0.3.9 (`async-io`, `blocking`), Rust >= 1.92, edition 2024. Check
APIs on docs.rs for the pinned version. The ksni README on GitHub is for master; in 0.3.9 menu callbacks take one
argument (`|_|`).

## Conventions
- **GSettings keys are constants**, `settings_key::*` and `window_key::*` in `config.rs`, never string literals.
  GSettings aborts on an unknown key. Add the constant when you add a schema key; a test checks them against the
  schema.
- Tests that need files use `testutil::TempDir`, with a unique name per test.
- Sysfs readers keep files open and `pread` at offset 0; never open and close per sample.
- Do not join reader threads on quit, since a blocked sysfs read can hang.

## Clippy and compile pitfalls (`-D warnings`)
- Use `is_multiple_of` instead of `% n == 0`.
- Do not borrow `format!(...)` passed to an `impl AsRef<..>` argument.
- Deprecated GTK calls fail the build. Allow them only where intended (ActionRow `icon_name`).
- `glib::clone!` uses the `#[weak]` / `#[strong]` attribute syntax.
- Use `.as_ref()` or `&*pane` on `Rc<dyn Pane>`; plain `&pane` does not compile.
