# Zen Focus: notes for AI agents

Zen Focus is a GTK4 + libadwaita hardware monitor for Ryzen CPUs on Linux ("HWMonitor for Ryzen"), written in Rust. It
reads the `ryzen_smu` driver's PM table, `k10temp` and other hwmon chips, with minimal overhead. It is a rewrite of the
Python prototype in `../zen-focus-py`.

## Where the detail lives

This file is a summary. The working rules are in `.kiro/steering/`. Kiro loads them automatically; other agents should
read the files that match the task. They are plain Markdown with a YAML header.

| File | Read when | Covers |
|---|---|---|
| `product.md` | always | Purpose, hard constraints, behaviour decisions, hardware, status |
| `workflow.md` | always | Working with the maintainer, commands, commit style, tooling pitfalls, environment |
| `rust.md` | editing Rust, `Cargo.toml` or the schema | Module map, pinned crates, conventions, clippy pitfalls |
| `ui-gnome.md` | editing `crates/zenf-ui/` | Following GNOME Settings, CSS rules, text and icon rules |
| `hardware.md` | editing `zenf-core` or `zenf-cli` | hwmon and `ryzen_smu` facts, PM table meanings, verified SMU commands |
| `cpu-benchmarking.md` | benchmarking, profiling or tuning work | Measurement method and the 5950X results |
| `performance.md` | measuring the app's own overhead | Profiling method and baseline numbers |
| `roadmap.md` | planning | Pulls in `docs/PLAN.md` and `README.md` |

The roadmap, decisions and measurements are in `docs/PLAN.md`. Hardware tuning prototypes and their findings are in
`docs/reference/tuning/` (start with its README).

## Rules every agent must follow

- **Never run Docker and never use sudo.** Give the maintainer the exact `make` command and ask for the error lines.
  For root-only work, write a script with a root check that the maintainer runs, then analyse its output files.
- **Say what is unverified.** State plainly when code was not compiled, not run or not seen on screen, in both the
  light and dark style.
- **Read-only without root.** Never grant user write access to the `ryzen_smu` mailbox files (`smn`, `smu_args`,
  `rsmu_cmd`, `mp1_smu_cmd`, `hsmp_smu_cmd`). Privileged features go through a polkit helper (Phase 7).
- **Never guess hardware values.** Unknown PM table versions show "unsupported". Never send an SMU command ID that is
  not verified for the CPU's codename.
- **Follow GNOME Settings and libadwaita.** Do not restyle libadwaita widgets; scope CSS to our own classes.
- **GSettings keys are constants** in `config.rs`, never string literals.
- **Licensing:** the code is MIT. Do not add GPL or third-party code except as separately licensed, clearly marked
  references (as in `docs/reference/tuning/ryzen_smu/`).
- **Keep slices small** and update `docs/PLAN.md` (Progress table and phase checklists) when a milestone is reached.

## Commands (repo root)

```
make build          # Docker: release build and compile data/schemas
make run            # host: run zenf-ui
make run-cli        # host: run zenf
make fmt | check | test   # Docker; check = rustfmt --check + clippy -D warnings
make install-dev    # host: desktop file and icons into ~/.local/share
```

## Keeping this file consistent

`.kiro/steering/` is the source of truth for rules and facts. When a rule changes, change the steering file first,
then this file if the change affects the summary above. Do not copy detail here: it costs context in every Kiro chat
and drifts out of date.
