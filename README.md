# PwR OptiCore

A lightweight, measurable and fully reversible system optimisation tool for
Windows 10 (1607+) and Windows 11. Project rules and roadmap (Turkish): [docs/PROJE.md](docs/PROJE.md).

## Install

Download `PwR-OptiCore-<version>-setup.exe` from the
[Releases](../../releases) page and run it (administrator rights are needed,
because the app changes system settings). A portable zip is published as
well. `SHA256SUMS.txt` lists the checksums of every file.

Uninstalling asks whether every change made by the app should be undone
first, and always removes the weekly cleanup task.

## Updates and privacy

No telemetry, no analytics. The only network access is the update check:
at start-up (can be turned off in Settings) and on request, the public list
of releases of this repository is read from GitHub. Nothing about the
computer is sent, and nothing is downloaded or installed without you; the
banner's *Download* button opens the installer link in your browser.

## Features

- **Overview:** hardware, Windows version/edition, current usage, last boot
  time (Event Log), recommended profile with reasons, before/after report.
- **Startup:** Run keys and Startup folders, publisher, recorded boot impact;
  enable/disable the Task Manager way (StartupApproved).
- **Performance:** High/Ultimate Performance power plan, Game Mode, visual
  effects (immediately applied via SystemParametersInfo).
- **Cleanup:** temp folders, thumbnail cache, error reports; size shown and
  confirmed first; irreversible and says so.
- **Privacy (optional):** advertising ID, tailored experiences, activity
  history, diagnostic data level (honest about Home/Pro), DiagTrack, telemetry tasks.
- **Profiles:** Balanced / Gaming / Low-end / Privacy suggest tweaks; the user
  edits the list; applied with a restore point.
- **Undo:** every change journaled with its previous value; undo one or all.

Every tweak is documented with sources in [docs/TWEAKS.md](docs/TWEAKS.md).

## Command line

`pwr-opticore-cli.exe` uses the same core, journal and safety rules as the
app (journal first, undo, confirmation for medium/high risk, one instance at
a time). It runs with the caller's rights: read-only commands work in a
normal terminal, commands that change the system need an administrator
terminal (exit code 3 otherwise).

```bat
pwr-opticore-cli analyze
pwr-opticore-cli list --json
pwr-opticore-cli apply performance.game_mode power.high_performance
pwr-opticore-cli profile gaming --restore-point
pwr-opticore-cli profile my-profile.opticore.json
pwr-opticore-cli startup disable OneDrive
pwr-opticore-cli cleanup run --target=user-temp,windows-temp
pwr-opticore-cli revert --all
```

`pwr-opticore-cli help` lists every command and option.

## Layout

```
crates/opticore-core   business logic, no UI dependency
  src/sys/             Windows API wrappers — the only place `unsafe` is allowed
  locales/*.json       translations for strings produced by the core
crates/opticore-app    Slint (fluent style) desktop UI
  ui/*.slint           UI markup (texts wrapped in @tr)
  lang/<lang>/LC_MESSAGES/opticore-app.po   UI translations (gettext)
  res/opticore.manifest  requireAdministrator + PerMonitorV2 DPI awareness
docs/TWEAKS.md         technical reference of every tweak
```

## Build (Windows)

Requirements: Rust stable (MSVC toolchain) and Visual Studio Build Tools
(the "Desktop development with C++" workload provides `link.exe` and `rc.exe`).

```bat
cargo build --release
```

The executable is `target\release\pwr-opticore.exe`. It always asks for
administrator rights (UAC) because the manifest requires them.

Checks that must pass before every commit:

```bat
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Runtime files

Everything lives in `%ProgramData%\PwR-OptiCore\`:

| Path | Content |
|---|---|
| `settings.json` | language, theme, compatibility (software rendering) mode |
| `logs\opticore.log` | log file; rotated to `opticore.1.log` above 4 MB |
| `journal\` | change journal (from stage 1) |
| `renderer.probe` | exists only while the GPU renderer is starting |

Set `OPTICORE_LOG=debug` (or `trace`) for more detailed logs.

## Rendering and fallback

The UI uses Slint's OpenGL renderer (FemtoVG) when it works and falls back to
the software (CPU) renderer otherwise:

1. If the window cannot be created or shown with OpenGL, the app restarts
   itself with `--software-renderer` (no second UAC prompt: the child inherits
   the elevated token).
2. If the process dies while the GPU renderer is starting (driver crash), the
   leftover `renderer.probe` file makes the next start use the software
   renderer.
3. In both cases compatibility mode is saved in the settings and a notice is
   shown. The user can switch it in *Settings → Graphics*.

`--software-renderer` can also be passed by hand.

## Translations

- **UI texts**: wrap the English text in `@tr("...")` in a `.slint` file and add
  the Turkish line to `crates/opticore-app/lang/tr/LC_MESSAGES/opticore-app.po`.
  The test `tests/translations.rs` fails if a string is missing or stale.
  The `.po` file can be edited with any gettext tool (e.g. Poedit).
- **Core texts** (tweak names, descriptions...): add the key to both
  `crates/opticore-core/locales/en.json` and `tr.json`; a unit test checks
  that the two catalogs have the same keys.

The default language follows the Windows display language (Turkish or
English, otherwise English) and can be changed in *Settings*.

## Change journal

Every change goes through `opticore_core::journal::Transaction`, which writes
the previous value to `journal\<entry>.json` (and flushes it to disk) before
touching the system. Failed applies roll back automatically; entries left
`in_progress` by a crash are rolled back at the next start. Undo restores the
recorded previous values (newest first). Details: `crates/opticore-core/src/journal.rs`.

The data directory is owned by Administrators and writable only by
Administrators and SYSTEM, because the elevated app trusts the journal.

Progress notes and VM test lists per stage (Turkish): [docs/ILERLEME.md](docs/ILERLEME.md).

## Test build without Visual Studio (optional)

For a quick try in a VM, a GNU-toolchain build can be cross-compiled from
Linux (`rustup target add x86_64-pc-windows-gnu`, MinGW-w64 installed):

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

The official target remains `x86_64-pc-windows-msvc`.
