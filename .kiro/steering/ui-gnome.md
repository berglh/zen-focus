---
inclusion: fileMatch
fileMatchPattern: ["crates/zenf-ui/**", "data/icons/**"]
---
# UI and CSS: follow GNOME Settings

The reference is `gnome-control-center` (gitlab.gnome.org/GNOME/gnome-control-center). It is plain libadwaita, and
Ubuntu's patches to it do not change styling. Build widgets the way it does:
- About-style facts: `adw::ActionRow` with the `property` class (`panels/system/about/cc-about-page.blp`).
- Sidebar: a `ListBox` with the `navigation-sidebar` class, an icon and a label in a grid, the separator as a row
  header (`shell/cc-panel-list.blp`, `cc-panel-list.c`). Our only addition is the accent outline on the selected row.
- A list of choices: a sub-page pushed onto the `adw::NavigationView` in `content.rs`, with a group of `AdwActionRow`s
  each with a radio `CheckButton` prefix (`panels/sound/cc-alert-chooser-page.blp`). The opening row shows the current
  value and an arrow.
- Live values against a limit (PPT, TDC, EDC): `Gtk.LevelBar` rows like the battery bars in GNOME Settings > Power,
  scaled to the limit or to the highest value seen, with min and mean in a tooltip. When every core shows the same
  value (a package limit holds), collapse them to one row.
- Dense screens (Processor Info) use `InfoRow` from `constructors/list_box.rs`: one line, dimmed small title on the left
  (`dim-label`, `caption`), plain selectable value on the right, in a `boxed-list`.

## CSS rules (`crates/zenf-ui/resources/css/application.css`)
- **Never restyle libadwaita widgets.** Our stylesheet has a higher priority than libadwaita's, so any rule of ours on
  their widgets wins regardless of specificity. Backgrounds, separators, corners, shadows and text styles come from
  libadwaita (`.boxed-list`, `.card`, `dim-label`, `caption`, `suggested-action`).
- **Scope selectors to our own classes.** A structural selector such as `toolbarview list` once matched every list in
  every page.
- Our classes add only small tints and sizes: `.feature-*`, `.temp-*`, `.accent-blue`, `.zenf-logo`. New classes are
  kebab-case.
- Syntax matches GNOME Settings' `shell/style.css`: two-space indent, one declaration per line, `var(--name)` and
  `color-mix(in srgb, <colour> N%, transparent)`. Do not use the GTK3 `@names` or `alpha()`. Variables:
  gnome.pages.gitlab.gnome.org/libadwaita/doc/main/css-variables.html
- To recolour an accent widget, re-point `--accent-bg-color` and `--accent-color` (see `.accent-blue`, like `.blue` in
  Settings). Do not set fixed colours on buttons.
- Delete retired rules; git keeps the history. Order the sections as the app does: window, sidebar, then each pane in
  sidebar order.
- Check every visual change in both the light and the dark style.

## Text
- Setting descriptions are one concise sentence with no full stop. Detail goes in the README Settings table.
- Avoid italic text in row subtitles: the top of the italic `f` in Ubuntu Sans is clipped.

## Icons
- Bundle icons under `zenf-` names so the system icon theme cannot restyle them. The Yaru icons are CC-BY-SA-4.0; see
  `resources/icons/NOTICE.md`. libadwaita's own icons (such as `adw-external-link-symbolic`) may be used.
- New icons under `~/.local/share/icons/hicolor` need `gtk-update-icon-cache -f -t`; `make install-dev` runs it.

## Tray and window quirks
- The AppIndicator extension handles clicks itself: a single click opens the menu after the double-click interval,
  double-click sends `Activate`, middle-click sends `SecondaryActivate`. GNOME Shell does not let other apps inspect
  windows, so a hidden window cannot be checked from outside the app.
- `Gdk-WARNING ... gdk_frame_timings_throttling_hint` when re-showing a hidden window is an upstream GTK 4.24.1
  diagnostic (reproduced with a minimal Python app). It is harmless; leave it unfiltered.
