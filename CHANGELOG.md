# Changelog

All notable changes to the Linux/Proton fork are documented here.

> **Where the Rust engine's history lives.** The engine under `rust/` is released by tag, with an
> installer and checksums attached to each one, so its changelog is the release list:
>
> - [`rust-v0.2.14`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.14) - README redesign: centered header and badges, current Library screenshot, lean install steps, Rust features separated from the frozen Python manager, Python details moved to `docs/PYTHON_LEGACY.md`, and data-location/NSFW wording corrected. No runtime changes from 0.2.13
> - [`rust-v0.2.13`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.13) - loading-screen-inspired backdrop with muted pastel horseshoes falling and turning slowly over subtle facets, shared by Light and Dark; pause and reduced motion; accessible menu flows: keyboard mod selection, Remove disabled without selection, Clear search, Discover retry/stale guard and Default always visible
> - [`rust-v0.2.12`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.12) - Umamusume-inspired race-day theme for the window: cream/green/pink/gold palettes, accessible contrast in Light, Dark and High contrast, live System theme, 12 px badges/help text and 17 px section headings; Tk Light status colours aligned
> - [`rust-v0.2.11`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.11) - apply verifies prepared receipts once per mod; health reuses each source hash; health and plan reuse the metadata fingerprint when metadata opens successfully.
> - [`rust-v0.2.10`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.10) — launch preflight against `active.json` (`umml preflight`, `launch --anyway`); prepared-mod receipt (source hash, metadata fingerprint, revision) with stale = needs prepare; read-only mod health rules (`stale-prepared`, `missing-target`); `umml health`; `status` gains `stale_mods` and `drifted_targets`
> - [`rust-v0.2.9`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.9) — read-only add-on inventory (Settings, `umml addons`); apply/restore proven not to touch add-on files; atomic rename retries on Windows access denied
> - [`rust-v0.2.8`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.8) — installs and updates go through one FIFO queue with progress; downloads get their own timeouts, retry once and leave no partial file; concurrent writes no longer collide
> - [`rust-v0.2.7`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.7) — detection reads every Steam source mature managers read (HKLM keys, both library lists, app manifests, folder scan, uninstall entries); `umml detect --explain`
> - [`rust-v0.2.6`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.6) — UABE Mod Installer packages (EMIP) applied like any mod; four detection fixes
> - [`rust-v0.2.5`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.5) — no console window flashing on status polling
> - [`rust-v0.2.4`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.4) — no console window beside the app; status pills centred
> - [`rust-v0.2.3`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.3) — `umml status`; window, executable and installer carry an icon
> - [`rust-v0.2.2`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.2) — Discover covers load; README corrected
> - [`rust-v0.2.1`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.1) — static C runtime; Linux builds; covers still blank
> - [`rust-v0.2.0`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.2.0) — Discover screen; **broken on a clean Windows** (`0xC0000135`)
> - [`rust-v0.1.0`](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases/tag/rust-v0.1.0) — first public build
>
> Everything below documents the Python manager and its compatibility layer.

## [1.5.0-linux.6] - 2026-07-21

### Fixed

- Proton LocalLow discovery now resolves `drive_c`, `users`, Windows usernames,
  `AppData`, `LocalLow`, publisher, and game directories case-insensitively.
- Current Steam Global data under `Cygames/Umamusume` is detected on Linux
  filesystems instead of being missed by the older lowercase-only join.
- Bounded sibling scans accept renamed but structurally valid LocalLow data
  directories containing both `meta` and `dat` without recursively crawling the
  entire prefix.

### Validation

- Added direct uppercase/mixed-case LocalLow tests.
- Added an end-to-end Mint manifest + Proton `Cygames/Umamusume` fixture.
- 36 tests, Python compilation, and shell validation pass locally.

## [1.5.0-linux.5] - 2026-07-21

### Changed

- Replaced `umml_detection_hotfix.py`, `umml_manual_location_fix.py`, and
  unreliable project-local `sitecustomize.py` activation with one
  `umml_autodetect` package activated directly by `UMML.py`.
- Steam roots, libraries, game candidates, Proton prefixes, and data candidates
  are now independently discovered and scored before pairing.
- `umml-doctor` now prints detailed evidence and selection reports.

### Added

- Debian/Mint, uppercase/lowercase XDG, legacy native, Flatpak current/legacy,
  Snap normal/hidden, and system Steam-root coverage.
- Old/new `libraryfolders.vdf`, `config/libraryfolders.vdf`, and legacy
  `BaseInstallFolder_*` parsing.
- Runtime `/proc` Steam/Proton environment discovery.
- Case-insensitive Steam directory resolution and symlink-preserving paths.
- Independent cross-library prefix search and newest-prefix selection via
  `pfx.lock` time.
- Standard-library Valve KeyValues fallback parser.
- Behavioral reference documentation for Protontricks, Lutris, and Valve Proton.

## [1.5.0-linux.4] - 2026-07-21

- Fixed manual selection for symlinked games and separate Proton data.

## [1.5.0-linux.3] - 2026-07-21

- Added Mint/Debian Steam discovery and manual game selection.

## [1.5.0-linux.2] - 2026-07-21

- Added self-contained DEB and AppImage packages.

## [1.5.0-linux.1] - 2026-07-21

- Added the initial polished Linux/Steam Proton port.
