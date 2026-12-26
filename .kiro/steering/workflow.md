---
inclusion: always
---
# Working with the maintainer

- **Never run Docker.** It needs sudo and the maintainer runs it. Give the exact `make` command and ask for the error
  lines.
- You may run host-side commands: read `/proc` and `/sys`, run built binaries under `timeout`, `make install-dev`.
- **You never use sudo.** For anything that needs root (SMU commands), write a script with a root check that the
  maintainer runs with sudo, have it write CSV files owned by the maintainer, then analyse those files yourself.
- The hardware tuning scripts are kept as reference designs in `docs/reference/tuning/` (`core_boost.py`,
  `set_limits.py`, `sweep_ppt.sh`, `final_bench.sh`, with a README). Base the Phase 5, 7 and 8 features on them. They
  are not part of the build; do not add GPL or third-party code there.
- **Be explicit about what is unverified.** Say plainly when code was not compiled, not run or not seen on screen.
  Offline renders or measurements are not proof of what the app shows; the maintainer checks visuals in both styles.
- Keep slices small, runnable and judgeable by eye. Confirm scope before going beyond the request.
- When a milestone is hit, update `docs/PLAN.md` (Progress table and the phase checklists).
- `AGENTS.md` is a short summary of these steering files for other AI tools. When a rule here changes, update the
  matching line in `AGENTS.md` too; never copy detail into it.
- Commit messages use `(type): Message`, for example `(feat): Add temperature colours`. Ask before adding a
  Co-authored-by trailer; its value is not recorded.

## Commands (repo root)
```
make build          # Docker: release build and compile data/schemas (needed before run)
make run            # host: zenf-ui with GSETTINGS_SCHEMA_DIR=data/schemas
make run-cli        # host: zenf
make fmt | check | test   # Docker; check = rustfmt --check + clippy -D warnings
make install-dev    # host: desktop file and icons into ~/.local/share, refreshes the icon cache
make uninstall-dev
```
`make SUDO= ...` turns off sudo if the maintainer joins the docker group.

## Tooling pitfalls
- Edit existing files in place. Do not create copies with a `.new` suffix. New files need their parent directory first.
- Do not edit CSS with `sed` patterns that contain `/*`: it once stripped 16 comment openers from `application.css`. Use
  targeted replacements and check that `/*` and `*/` counts still match afterwards.
- Run searches after edits, not in the same parallel batch.
- Makefile recipes need tabs.
- Do not kill processes with `kill $VAR`; use `timeout`. The app shares its ID with the Python prototype, so close one
  before running the other.

## Environment
- Host: Ubuntu 26.10, GNOME Shell 51, Wayland, GTK 4.24.1, libadwaita 1.10, the `ubuntu-appindicators` extension. There
  are no Rust or GTK dev packages on the host; everything compiles in the `ubuntu:26.04` Docker image.
- Settings live in dconf under `/com/github/berglh/zen-focus/`. They are shared with the Python app (same schema ids).
- Outside this repo: `../ryzen_smu` has uncommitted fixes to `scripts/test.py` and `scripts/monitor_cpu.py`, and the
  world-readable sysfs mode change in `drv.c` that the maintainer plans to send upstream (see `docs/PLAN.md` §7.1).
