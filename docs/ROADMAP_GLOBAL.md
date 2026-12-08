# Global server roadmap

Status: agreed · Date: 2026-12-08 · Baseline: `main` at `4fd82f4` (`0.2.0~alpha22`)

Alpha22 was fast-forwarded onto `main` on 2026-12-08. The earlier 217-commit
divergence was the normal `release/*` → tag flow, not neglect: releases are
published from a `release/<version>` branch, and that branch must be merged back
before a version is announced.

## Decisions recorded

| decision | value |
|---|---|
| Scope | Player side, Global server, Windows primary |
| Language | Rust; v1 is a small manager (~4–6k lines), not a port of ~35k |
| Method | The Python build is a behaviour oracle; fixtures first, no source translation |
| UI | Embedded WebView (Tauri): no external browser, CSS themes |
| UI boundary | Local assets only, CSP set, commands allow-listed, no local HTTP server |
| GameBanana | Catalogue via API; no embedded copy of the website (0 of 41 sampled files returned HTML) |
| Linux | WebKitGTK, one supported distribution, no bundled CEF |
| Out of v1 | Creator workspace, Studio, Veteran Roster, legacy UMML layer, JP/TW/KR |
| Extractor daemon | Separate product, not a manager feature |
| Licence at the root | Risk accepted by the maintainer (2026-12-08); recorded, not resolved |

## Objective

Make Uma Mod Manager the default way a **Global** (Steam, English) player
installs and removes mods, and lower the cost of producing one.

Success is measured on three numbers, not on features shipped:

1. Downloads of the Global tool listing (GameBanana hub 22548).
2. Share of first installs that reach Apply without a manual step beyond the
   archive download.
3. Issues opened per release (evidence that onboarding stops failing).

## Evidence

| Claim | Evidence | Confidence |
|---|---|---|
| The Global server is moddable today | Hachimi Edge supports "the Steam version for the Global server"; UMML loads Global ZIPs from the GameBanana hub | source |
| The Global hub is larger than the Japan hub | GLOB 22548: 31 mods, 3 tools, 11 requests · JP 22547: 6 mods | measured |
| The real market size is the legacy loader | UMML tool page: 15,187 downloads, 93,489 views, 204 posts | measured |
| Current share is ~3% of that | alpha22 assets: 439 win64 + 51 AppImage + 20 deb ≈ 510 | measured |
| The audience is Windows | ~86% of alpha22 downloads are the win64 ZIP | measured |
| The dominant friction is the game patch, not the install | "the game updated and replaced some modified files" requires a loader reinstall | source |
| Global detection already works | `umml_autodetect/model.py:9-13`, `locallow.py:70`, `tests/test_locallow_detection.py`, `tests/test_manager_platform_bridge.py` | inspected |
| Region is a label, not behaviour; default is `japan` | `umml_manager/regions.py:37-53` | inspected |
| Alpha22 did not touch region, install, discovery or deploy | diff `dd204f3..4fd82f4`: only `gamebanana_previews.py` (+642) and `ui_discover.py` (+/- 18) in those areas | measured |
| A quarter of the Global catalogue is 7z or rar | 41 files probed 2026-12-08: zip 31, 7z 8, rar 2, html 0 | measured |
| The CLI cannot be a test oracle | `apply` hard-wires the process check; the engine accepts an injected one | inspected |

A competitor outside GitHub exists (`codeberg.org/KXDE/umamusume-mod-manager`)
and has not been analysed. Absence of a competitor is not proven.

## What the evidence says

1. **Distribution is the bottleneck, not capability.** The deployment engine is
   stronger than anything else in the scene; almost nobody can find it.
2. **The advertised flow asks for more work than the tutorial it replaces.**
   The legacy flow requires unzipping first; this manager already imports
   archives (`umml_manager/store.py:375`), so the advantage exists but is not
   visible.
3. **The one ecosystem-wide pain nobody solves is post-patch recovery.**
   External-change detection and target-bound baselines already exist
   (`umml_manager/engine.py:660-682`); they are not turned into a user action.

## Scope decisions

- **Windows is the primary target.** 86% of downloads. Windows packaging,
  signing and onboarding get priority.
- **Linux must work, not be polished** (maintainer decision, 2026-12-08).
  Packaging and runtime correctness stay; desktop/theme/DE integration work
  does not block a release. With an embedded WebView this means WebKitGTK as a
  declared dependency, one supported distribution, and **no bundled CEF** —
  bundling a browser engine is how a working build becomes a 142 MB one with a
  new class of engine bugs.
- **Hachimi parity is a non-goal.** This project is not a translation loader.
  Detecting an existing Hachimi install and warning before touching those files
  is in scope; replacing it is not.
- **Frozen for this cycle:** Veteran Roster expansion and Studio feature work.
  The alpha22 branch added ~14.4k lines, most of it Veteran Roster. It does not
  move any of the three objective metrics.

## P0 — make it easier than the tutorial

### A. Fix the region default

- Problem: `umml_manager/regions.py:37-53` maps a listing whose name lacks a
  Global marker to `japan`.
- Work: return `unknown` (or `global`) instead of guessing `japan`; ask the user
  when a package declares no region.
- Acceptance: a test proves that `"Umamusume: Pretty Derby"` without a region
  marker does not resolve to `japan`; a package with `regions: []` does not
  block a Global profile.

### B. Archive-first import on the first screen

- Problem: the documented user flow says "unzip the mod folder beforehand", and
  24.4% of the sampled Global catalogue is 7z or rar — formats the native
  importer does not support at all.
- Work: surface drag-and-drop / file-pick import as the primary action, and add
  7z (plus rar, subject to its licence) to the extractor. The engine already
  imports archives (`umml_manager/store.py:375`).
- Acceptance: one real hub archive of each format imports, prepares and reaches
  a conflict plan with no manual extraction step; symlink and traversal cases
  stay covered by `tests/test_manager.py`.

### C. Re-apply after a game update

- Problem: a patch overwrites managed files, and the ecosystem answer is
  "reinstall the loader".
- Work: turn `_check_external_changes` (`umml_manager/engine.py:660-682`) into an
  explicit recovery action: "the game changed N managed files — re-apply this
  profile". Must not recapture baselines from modded state.
- Acceptance: apply a profile, overwrite one managed file to simulate a patch,
  open the manager, see one action, re-apply, and confirm the profile is
  restored while the vanilla baseline is unchanged (`engine.py:639-643`
  still passes).

### D. Manual installation path on first run

- Problem: the Hachimi Edge installer fails on Global because the path is not
  auto-detected; a manager that fails silently inherits that complaint.
- Work: if detection finds nothing, present a manual field with the expected
  Global layout (`AppData/LocalLow/Cygames/Umamusume`) and a concrete example.
- Acceptance: detection forced to fail still yields a usable flow; no traceback
  reaches the user.

## P1 — reach

### E. Publish on the Global hub

Register the manager as a tool on GameBanana hub 22548 (where the 15k legacy
downloads live), with a three-step page: download, drag the archive, apply.

### F. Answer the open hub questions

Three standing questions in the hub have no adequate answer ("Modding guide?",
"How you actually mod the game", "UMML but linux"). Answering them costs
nothing and reaches users at the moment of failure.

### G. Publish the release commit on `main`

`main` is 217 commits behind the alpha22 build. Either publish the release
branch or document which branch produces releases. A repository that cannot
reproduce its own artifact is a trust problem, not a workflow preference.

### H. Windows code signing

An unsigned PyInstaller binary triggers SmartScreen for every Windows user.
Determine whether a free OSS signing programme applies before costing it.

## P2 — supply

The Global hub contains 31 mods. Consumption tooling cannot outgrow supply.
The creator workspace is the only feature in this project that no other
Umamusume tool offers; it should become "first mod in five minutes" once P0 is
done.

## Out of scope

Translation/UI parity with Hachimi · Linux desktop polish (runs, does not need
to be pretty) · JP/TW/KR as first-class regions · multi-install UX beyond
fail-closed behaviour.

## Risks

| Risk | Impact |
|---|---|
| No license at the root of the lineage | **Accepted as a risk by the maintainer on 2026-12-08.** Popularisation increases exposure of derived code; see `NOTICE.md` |
| Game patch changes asset layout | Baselines and prepared hashes become stale; the recovery flow must fail closed |
| GameBanana HTML-only downloads | Already required a browser bridge in alpha22; an external dependency |
| Single maintainer | Every item above competes with the maintainer's other projects |

## Sequence

`A` → `C` → (`E` + `F` in parallel, no code) → `B` → `G` → `H`.

A first, because it is small and wrong today. C second, because it is the only
feature in this list that no other tool in the scene can offer.
