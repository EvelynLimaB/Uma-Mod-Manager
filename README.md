# Uma Mod Manager 🏇

[![Legacy compatibility checks](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/python-checks.yml/badge.svg)](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/python-checks.yml)
[![Linux Manager checks](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/manager-checks.yml/badge.svg)](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/manager-checks.yml)
[![Windows Manager checks](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/manager-windows-checks.yml/badge.svg)](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/manager-windows-checks.yml)
[![Rust engine checks](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/rust-checks.yml/badge.svg)](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/rust-checks.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-7651a8.svg)](LICENSE)

**Uma Mod Manager** is a mod manager and mod-development workspace for **Umamusume Pretty Derby**.
It is a fork and continuation of [UMML / UmaMusume Mod Loader](https://github.com/tumugu/UmaMusume_Mod_Loader).

> Make installing mods safe and boring, and make creating mods easy enough that more people
> actually make them.

- 🎮 **Players** get installation detection, validated imports, automatic preparation, profiles, options, conflict explanations, verified deployment, restoration, and diagnostics.
- 🛠️ **Mod creators** get package workspaces, source-bundle inspection, character/dress/part targeting, compatibility editing, configurable variants, validation, testing, and growing asset/data tools.

No user should need to manually prepare or re-prepare a mod. That is internal plumbing and belongs inside the Manager rather than beside the Apply button.

![The Discover tab: a grid of mod covers with title, author, category and an Install button on each, an NSFW toggle, a search box and page navigation](docs/images/window.png)

| I want to… | Go here |
|---|---|
| **install it and play** | [Install](#install-windows-global) |
| **know what works today** | [Status](#status) |
| **read or build the code** | [`rust/README.md`](rust/README.md) |
| **learn how it works** | [Understanding the Program](docs/ENTENDENDO_O_PROGRAMA.md) — a 17-chapter course |
| **run it on Linux** | [`docs/LINUX.md`](docs/LINUX.md) |
| **know where it is going** | [What I actually want from this](#what-i-actually-want-from-this) |

## Install (Windows, Global)

1. Open [Releases](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases?q=rust-v)
   and take `umml-<version>-windows-x64-setup.exe` — currently **`0.2.13`**.
2. Run it. It installs for the current user only (*no administrator prompt*) and adds a Start Menu
   entry; a desktop shortcut is optional.
3. Verify the download first if you like:
   `Get-FileHash <file> -Algorithm SHA256` against `SHA256SUMS.txt`.
4. Prefer no installer? Take the portable `...-unsigned.zip`, unzip it and run `Run.cmd`.
5. **Check it worked.** Open **Uma Mod Manager** from the Start Menu. The window opens on your
   library, with Discover, Conflicts and Settings in the tabs along the top.

> [!NOTE]
> **What it needs.** Windows 10 or 11, 64-bit, and the WebView2 runtime — which ships with Windows
> 11 and is a Microsoft download on Windows 10. No administrator rights, and no Visual C++
> redistributable, because the C runtime is linked statically.

The installer does not touch `PATH`, so the command line lives inside the program folder:
`"%LOCALAPPDATA%\Programs\Uma Mod Manager\umml.exe" --version` prints `umml 0.2.13` for that build. The portable
zip has the same binaries beside `Run.cmd`.

> [!WARNING]
> **The build is not code-signed.** Windows may warn that the publisher is unknown, and some
> machines go further and refuse the executable outright. `Run.cmd` (portable) and the release
> notes say exactly what to do in that case — read them before assuming the app is broken.

> [!TIP]
> **If launching says "Access is denied".** That is the unsigned-build block, and Windows gives no
> other detail. In order:
>
> 1. Right-click the executable, **Properties**, tick **Unblock**, apply, try again. This is the
>    Windows procedure for files it marked as downloaded.
> 2. Check whether your antivirus quarantined it, and if so restore it and exclude the program
>    folder.
> 3. Fall back to the portable zip and start `Run.cmd`. It prints this same advice without closing
>    the window, which at least tells you the block happened.
>
> Only the third one was reproduced here. The first two are the documented procedures, not
> something this project measured.

> [!NOTE]
> **Where your stuff lives.** Everything the manager writes is in `%LOCALAPPDATA%\UMML Manager`:
> mods, prepared files, vanilla baselines, profiles, logs. Uninstalling removes the program;
> deleting that folder removes the data. Uninstalling deliberately does **not** delete your mods.

> [!IMPORTANT]
> **Scope.** Global server, Windows x64. On Linux the engine ships as **CLI and MCP server only** —
> no window — see [`docs/LINUX.md`](docs/LINUX.md).

## Status

- **Rust engine `0.2.13`** — the version to install. Loading-screen-inspired pastel horseshoe backdrop, accessible Light/Dark/System/High contrast themes, keyboard-friendly mod selection, Clear search and Discover recovery; **222 tests**, clippy clean, C runtime linked statically.
  Unsigned, so SmartScreen may warn on first run. The `0.2.10` release was the one installed and started on a clean Windows (Windows Sandbox, no Visual C++ redistributable).
- **Python manager `0.2.0~alpha22`** — frozen reference. Windows portable, Debian and AppImage
  packages are produced from that same source and validated independently. Keep the previous
  package for rollback, verify checksums, close the game before write operations, and use
  expendable or independently backed-up data for recovery testing.
- The preserved original UMML compatibility layer remains `1.5.0-linux.6`; it is the version of
  neither manager.

## Two implementations

| | what it is | state |
|---|---|---|
| [`rust/`](rust/README.md) | the engine under development: CLI, native window, MCP server | **`0.2.13`** — the build to install. Windows x64, Global |
| the Python manager at the root | the original manager, kept as the **behavioural oracle** | frozen at `0.2.0~alpha22` |

The Python build is not abandoned. It is the reference that decides what the Rust build must do in
the situations nobody documented, and it keeps shipping for Linux, where the Rust window does not
exist yet.

## What I actually want from this

I want to send someone a link. They install it, their mods work, nothing breaks.

The build I published in December installed cleanly and then refused to start on a Windows that had
no Visual C++ runtime, which is what a fresh install looks like. The distance between that sentence
and reality is a short list of concrete things.

The Rust build is what you download. The Python manager stays around as the oracle for the question
"what did the old one do here?", and it has answered that more than once.

On Linux the CLI and the MCP server build and pass their tests on a plain Ubuntu runner. The window
is missing because nobody wrote its packaging yet.

Discover needs to work without anyone thinking about it. The covers load on the first try. Adult
content stays hidden unless you ask for it.

SmartScreen still warns people, and on some machines it does worse than warn. A certificate is the
honest fix; an explanatory paragraph does not stop a block from happening.

Today the app checks whether your mods have new versions and has no idea about its own. That needs
to change too.

Most of my testing happens on machines that are not mine, and that is where the worst bugs came
from: a clean Windows without the C runtime, unsigned files refused by policy, a log reporting
success while the covers were blank. All three appeared the moment the program ran somewhere new.

And I keep studying what I built. [`docs/ENTENDENDO_O_PROGRAMA.md`](docs/ENTENDENDO_O_PROGRAMA.md)
is seventeen chapters written to be listened to, because that is how I study, and it doubles as a
check that I can still explain the code.

## What I won't do

I won't port a Python feature just because it exists. The old build is the oracle for behaviour, and
that is a different job from a checklist of work.

There will be no web browser inside the manager. The window shows data from a provider's API and
draws it with our own HTML. Third-party scripts do not get to run next to something that writes into
a game folder.

I won't ask you to configure what the program can find on its own. Detection is evidence, not a
question to ask first.

And I won't promise a filter that cannot exist. Adult content is flagged by whoever uploaded it.
That is a proxy, and the feature documentation says so instead of claiming a classifier that gets it
right every time.

## Start here

**Rust engine** — the build under development:

| Document | What it answers |
|---|---|
| [`rust/README.md`](rust/README.md) | how to build it, how to test it, and the order to read the 19 modules |
| [Understanding the Program](docs/ENTENDENDO_O_PROGRAMA.md) | a 17-chapter course: why each module exists, what breaks without it, how to add a feature |
| [`docs/LINUX.md`](docs/LINUX.md) | what works on Linux and what deliberately does not |
| [`docs/SIGNING.md`](docs/SIGNING.md) | why the build is unsigned and what a certificate would change |
| [`docs/STATUS.md`](docs/STATUS.md) | environment, commands, field evidence, and the traps already paid for |

**Python manager** — the frozen reference build:

- [Alpha22 Community Test notes](docs/releases/0.2.0-alpha.22.md)
- [Testing and feedback](docs/TESTING_AND_FEEDBACK.md)
- [Player guide](MANAGER_README.md)
- [Mod creator guide](docs/MOD_CREATOR_GUIDE.md)
- [Package manifest reference](docs/MANAGER_MOD_MANIFEST.md)
- [GameBanana provider](docs/GAMEBANANA_PROVIDER.md)
- [Release process](docs/RELEASE_PROCESS.md)
- [Project vision](docs/PROJECT_VISION.md)
- [Architecture and safety boundaries](docs/MANAGER_ARCHITECTURE.md)
- [Branding and compatibility identifiers](docs/BRANDING_AND_COMPATIBILITY.md)
- [Third-party notices and lineage](NOTICE.md)
- [Documentation index](docs/README.md)
- [Contributing](CONTRIBUTING.md)

## Player features

- Detect the game through Steam, through Proton or Wine on Linux, through DMM (the Japanese launcher), and in regional installs.
- Browse the Global and Japan GameBanana catalogues, choose the exact file, and see download counts fetched from the API. Previews are capped by size.
- Download directly when GameBanana serves the archive. When it serves a browser download page instead, the manager opens your browser and then adopts the finished archive from your Downloads folder once the size and hash match.
- Import local archives and folders, with the path, file type, file count and total size checked first.
- Keep every imported version immutable.
- Prepare and analyze compatible packages automatically in the background.
- Build named profiles with explicit load order and per-profile package choices.
- Explain exact file winners, dependencies, incompatibilities, region mismatches, stale preparation, and deployment blockers.
- Apply and restore profiles transactionally with target-bound vanilla baselines, journals, rollback, integrity checks, and external-change protection.
- Block game-file mutation while the game is running.
- Preserve settings, profiles, libraries, baselines, and recovery evidence across package upgrades.

<details>
<summary><strong>Creator features</strong> — from the Python build</summary>

### Creator features


- Create clean package workspaces instead of mystery folders and manual hash surgery.
- Inspect authored Unity source bundles and map them to the final game targets they own.
- Support one source bundle expanding into several final targets.
- Suggest likely models, textures, audio and costume targets when the bundle gives evidence for them.
- Edit package identity, affected characters, dresses, parts, regions, dependencies, incompatibilities, relative load order, tags, and compatibility notes through normal controls.
- Define profile-scoped single-choice and multi-choice variants for character, dress, colour, audio, quality, or optional components.
- Import edits as new immutable versions instead of rewriting the original package.
- Preserve an advanced manifest editor for cases the guided UI cannot express yet.
- Keep original UMML tools available through a guarded compatibility Studio while native workflows replace them.

</details>

<details>
<summary><strong>Read-only Uma data tools</strong> — from the Python build</summary>

### Read-only Uma data tools


The Veteran Roster workspace reads validated JSON from community exporters in the `umadump` / `UmaExtractor` family - tools that dump the game's own data files. It keeps cleaned snapshots with provenance and integrity metadata, rejects unrelated output, searches and inspects records, and exports JSON or CSV.

Alpha22 adds readable evaluation ranks (`S`, `S+`, `SS`, and higher tiers), `G–S` aptitude grades, corrected factor rarity resolution, `Lv N` skill acquisition levels, local-first portrait extraction, cached/preloaded costume portraits, retractable workspace panels, focus mode, filters, comparison, and shortlist tools.

Cached artwork and portraits found in the user's installed game may load automatically. New HTTPS artwork requests are never started by opening or scrolling the roster; they require **Load portrait online** or **Load all portraits online**. Local game databases and bundles are opened read-only, and all generated PNGs stay inside the Manager cache.

Supported provider families include:

- `rockisch/umadump`, the original classic `data.json` lineage;
- `NECOtype/UmaExtractor`, xancia's compatible fork, and related classic-format tools;
- `Werseter/umadump 2.0`, including `trained_chara_data.json`.

Uma Mod Manager credits and launches user-supplied external tools, but does not bundle projects that lack a compatible declared license.

</details>

## Core rules

Twelve rules, and the reason each one exists. A rule without a reason gets removed by the first
person who finds it inconvenient.

| # | Rule | Why it exists |
|---|---|---|
| 1 | Imported source versions are immutable | so a mod you applied yesterday is the same bytes today |
| 2 | Preparation and analysis never write game files | reading the game must have no consequences |
| 3 | Internal maintenance stays automatic; users choose profile and Apply | plumbing is not a setting |
| 4 | Resolution finishes before deployment begins | you cannot decide mid-write, after the disk already moved |
| 5 | Unknown package types, game builds, schemas or critical state fail closed | guessing about binary formats corrupts data quietly |
| 6 | Vanilla baselines come from verified originals, never from modded state | otherwise the "original" becomes a mod |
| 7 | Apply and restore are transactional and blocked while the game runs | an interrupted write must leave the disk as it was |
| 8 | Providers download and import, but never deploy | a catalogue is not permission to write |
| 9 | Detection is evidence, not certainty or permission | finding the game is not deciding for the user |
| 10 | External projects keep their names, authors, links and licenses | credit is not optional |
| 11 | Ordinary creator workflows should not require JSON editing | a tool that needs hand-edited manifests is a tool for its author only |
| 12 | Windows and Linux are independently validated first-class targets | a platform nobody tests is a platform that is broken |

## Python manager downloads

Permanent Community Test builds are published as GitHub prereleases after exact-head validation:

- [Community Test release workflow](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/manager-testing-release.yml)
- [Testing and feedback](docs/TESTING_AND_FEEDBACK.md)
- [Alpha22 release notes](docs/releases/0.2.0-alpha.22.md)

Technical package and command identifiers remain `umml-manager` for upgrade compatibility. See [Branding and compatibility](docs/BRANDING_AND_COMPATIBILITY.md).

### Windows portable

Download and extract `umml-manager_0.2.0-alpha.22_win64.zip`, then run:

```text
Uma Mod Manager.cmd
```

A compatibility launcher named `UMML Manager.cmd` remains during the migration window.

### Debian package

```bash
sudo apt install ./umml-manager_0.2.0~alpha22_amd64.deb
/usr/bin/umml-manager
```

### AppImage

```bash
chmod +x ./umml-manager_0.2.0-alpha.22_x86_64.AppImage
./umml-manager_0.2.0-alpha.22_x86_64.AppImage
```

Verify published artifacts using the accompanying checksum file:

```bash
sha256sum -c SHA256SUMS
```

<details>
<summary><strong>Community Test programme</strong> — from the Python build</summary>

### Community Test programme


Alpha22 is designed to collect reproducible player and creator feedback. The release contract provides:

- one exact version across Windows, Debian, AppImage, AppStream, and Git tags;
- SHA-256 checksums for every published package;
- an explicit platform and workflow test matrix;
- a structured **Testing feedback** issue form for successful, partial, and failed passes;
- a privacy-scrubbed support archive through **Settings → Create support bundle**;
- known limitations and rollback guidance in every Community Test release note;
- a prerelease workflow that refuses version drift and refuses to replace published artifacts silently.

Read [Testing and feedback](docs/TESTING_AND_FEEDBACK.md) before using a test build.

</details>

<details>
<summary><strong>GameBanana download behavior in alpha22</strong> — from the Python build</summary>

### GameBanana download behavior in alpha22


The Manager first attempts the API-supplied HTTPS file transfer. If GameBanana returns a browser-only HTML page instead of archive bytes, the Manager opens that selected file URL in the default browser and waits for the completed matching archive in the normal Downloads directory.

The browser-assisted bridge rejects partial files, symlinks, unrelated archives, and mismatched size/MD5 data. It is an interim compatibility path. Official `uma-mod-manager:` protocol / Remote Install integration is planned as the long-term replacement.

See [GameBanana provider](docs/GAMEBANANA_PROVIDER.md) for details and the `UMML_GAMEBANANA_DOWNLOAD_DIR` override.

</details>

## Player workflow

1. Launch Uma Mod Manager and confirm the detected installation in Settings.
2. Browse GameBanana or scan local folders in Discover.
3. Import a mod and let preparation and analysis complete automatically.
4. Enable packages in a profile, choose package options, and set load order.
5. Review Conflicts until the plan has no blockers.
6. Close the game and apply the profile.
7. Switch profiles or restore vanilla through the same verified deployment engine.
8. For a test report, use **Settings → Create support bundle**, inspect the JSON, and attach it to the structured issue form.

## Creator workflow

1. Select **Library → New package**, or select an imported mod and use **Inspect & edit**.
2. Add or inspect source assets in the editable workspace.
3. Review detected targets, characters, dresses, parts, and content types.
4. Correct or extend identity, compatibility, dependencies, tags, and profile options.
5. Validate and import the workspace as a new immutable version.
6. Test it in a dedicated profile, review conflicts, apply, switch, and restore.
7. Publish the package with its manifest, credits, version, and compatibility notes.

The detailed workflow is in [Mod creator guide](docs/MOD_CREATOR_GUIDE.md).

## Repository layout

| Area | Purpose |
| --- | --- |
| [`rust/`](rust/) | the Rust engine: core modules, CLI (`umml`), window (`umml_ui`), MCP server (`umml-mcp`), tests and fixtures |
| [`ui/`](ui/) | the window's front end: HTML, CSS and JS, compiled into `umml_ui` |
| `umml_manager/` | Python manager: library, providers, inspection, profiles, UI, resolver, deployment, diagnostics, support reports |
| `docs/` | player, creator, testing, release, architecture, packaging, safety and roadmap documentation |
| `tests/` | synthetic regression, failure-injection, GUI, package, privacy and platform tests |
| `scripts/`, `packaging/` | Windows, Debian, AppImage, source-install, metadata and release tooling |
| `UMML.py`, `UMML_core.py`, `umml_autodetect/` | original UMML compatibility layer and reusable upstream-derived behavior |
| `umml_runtime/`, `runtime_bridge/` | optional experimental runtime protocol, kept outside ordinary mod deployment |

## Development

```bash
python3 -m venv .venv
. .venv/bin/activate
python -m pip install --upgrade pip setuptools wheel
python -m pip install -r requirements.txt -r requirements-build.txt
python -m pip check
python scripts/audit_manager.py
python scripts/audit_branding.py
python scripts/audit_release.py
bash scripts/check_manager.sh
```

For the Rust engine, read [`rust/README.md`](rust/README.md) — it lists the build commands, the test
layers and the order to read the modules.

Windows contributors can use the equivalent PowerShell virtual-environment activation and run the
same Python checks. Native Windows packaging is validated in its own workflow.

## Contributing and testing

Read [Contributing](CONTRIBUTING.md) and [Testing and feedback](docs/TESTING_AND_FEEDBACK.md).

> [!CAUTION]
> Do not commit or attach copyrighted game assets, decrypted metadata, personal roster data,
> downloaded mods without redistribution permission, credentials, generated packages, or unreviewed
> support reports.

## Lineage and legal status

Uma Mod Manager is forked from and preserves the work of **UMML / UmaMusume Mod Loader** and its contributors. The existing MIT license and copyright notice remain intact. New project contributions are made under the same repository license unless stated otherwise.

Third-party mods, extractors, viewers, libraries, and community tools retain their original authorship and licenses. See [NOTICE.md](NOTICE.md).

This project is not affiliated with Cygames. Do not distribute copyrighted game assets or decrypted game databases through this repository.
