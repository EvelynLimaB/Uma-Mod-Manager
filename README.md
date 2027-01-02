<div align="center">

# Uma Mod Manager

**A mod manager for Umamusume Pretty Derby — Windows x64, Global.**

[![Rust engine checks](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/rust-checks.yml/badge.svg)](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/rust-checks.yml)
[![Documentation checks](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/docs-checks.yml/badge.svg)](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/docs-checks.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-7651a8.svg)](LICENSE)

</div>

**Uma Mod Manager** installs, prepares, applies and restores mods for **Umamusume Pretty Derby** on the
Global server. It is a fork and continuation of [UMML / UmaMusume Mod Loader](https://github.com/tumugu/UmaMusume_Mod_Loader).

> Make installing mods safe and boring, and make creating mods easy enough that more people
> actually make them.

![Uma Mod Manager in the Dark theme, Library tab: five enabled mods listed with version, source, size and state; a details panel for the selected mod; Preview profile plan, Restore vanilla and Apply profile actions; the pastel horseshoe backdrop visible behind the panels](docs/images/window.png)

| I want to… | Go here |
|---|---|
| **install it and play** | [Install](#install-windows-global) |
| **know what works today** | [What's in this version](#whats-in-this-version) |
| **read or build the Rust engine** | [`rust/README.md`](rust/README.md) |
| **use the frozen Python manager** | [Python manager](#python-manager-frozen-reference) |
| **learn how it works** | [Understanding the Program](docs/ENTENDENDO_O_PROGRAMA.md) — a 17-chapter course |
| **run the CLI or MCP server on Linux** | [`docs/LINUX.md`](docs/LINUX.md) |
| **contribute** | [Contributing](#contributing-and-testing) |

## Install (Windows, Global)

1. Open [Releases](https://github.com/EvelynLimaB/Uma-Mod-Manager/releases?q=rust-v) and take
   `umml-<version>-windows-x64-setup.exe` — currently **`0.2.13`**.
2. Run it. It installs for the current user only (*no administrator prompt*) and adds a Start Menu
   entry; a desktop shortcut is optional.
3. Verify the download first if you like: download `SHA256SUMS.txt` from the same Release and compare
   it with `Get-FileHash <file> -Algorithm SHA256`.
4. Prefer no installer? Take the portable `...-unsigned.zip`, unzip it and run `Run.cmd`.
5. **Check it worked.** Open **Uma Mod Manager** from the Start Menu. The window opens on your
   library, with Discover, Conflicts and Settings in the tabs along the top.

> [!NOTE]
> **What it needs.** Windows 10 or 11, 64-bit, and the WebView2 runtime — which ships with Windows
> 11 and is a Microsoft download on Windows 10. No administrator rights, and no Visual C++
> redistributable, because the C runtime is linked statically.

The installer does not touch `PATH`, so the command line lives inside the program folder:
`"%LOCALAPPDATA%\Programs\Uma Mod Manager\umml.exe" --version` prints `umml 0.2.13` for that build.
The portable zip has the same binaries beside `Run.cmd`.

> [!WARNING]
> **The build is not code-signed.** Windows may warn that the publisher is unknown, and some
> machines go further and refuse the executable with "Access is denied". Try **Properties →
> Unblock**, check whether your antivirus quarantined it, or fall back to the portable zip and start
> `Run.cmd`, which prints the same advice without closing the window. Only the `Run.cmd` path was
> reproduced here; the first two are documented Windows procedures. Full options are in
> [`docs/SIGNING.md`](docs/SIGNING.md).

> [!NOTE]
> **Where your stuff lives.** The manager's own data is in `%LOCALAPPDATA%\UMML Manager`: mods,
> prepared files, vanilla baselines, profiles and logs. **Apply** and **Restore vanilla** write into
> the detected game installation using those baselines. Uninstalling removes the program; deleting
> the manager folder removes the manager's data. Uninstalling deliberately does **not** delete your mods.

> [!IMPORTANT]
> **Scope.** Global server, Windows x64. On Linux the engine ships as **CLI and MCP server only** —
> no window — see [`docs/LINUX.md`](docs/LINUX.md).

## What's in this version

**Rust engine `0.2.13`** is the build to install. It is unsigned, so SmartScreen may warn on first
run. The `0.2.10` release was the one installed and started on a clean Windows (Windows Sandbox,
no Visual C++ redistributable).

| Area | What it does |
|---|---|
| **Library** | Lists installed mods with version, source, size and state; enables or disables them; creates and switches profiles; searches the library; imports folders and archives by button or drag and drop; shows mod details; updates, prepares and removes a mod; keeps an activity log. |
| **Discover** | Searches the Global GameBanana catalogue by name, category and sort order; loads covers, lists a submission's files and installs or updates a mod. Entries the catalogue marks as NSFW stay hidden until you turn on **NSFW**. The window renders its own HTML from the provider API; no remote script or third-party HTML runs in it. |
| **Conflicts** | Previews the selected profile's plan: the target, the mod and version behind it, and the blockers. |
| **Apply and restore** | Writes the selected profile transactionally with target-bound vanilla baselines, a journal, ownership checks, rollback and external-change protection. Blocked while the game is running. **Restore vanilla** puts the captured baselines back. |
| **Settings** | Detects the game from Steam libraries, Windows registry and usual install paths, and records its paths; shows the manager folder and a read-only add-ons inventory; edits the game data directory, metadata database and key when needed; chooses the theme and pauses the background. |
| **Themes** | Dark (default), Light, High contrast and System. Light and Dark share layout and motion; the loading-screen-inspired pastel horseshoe backdrop is original inline SVG, hidden in High contrast, paused from Settings, and stopped by the OS reduced-motion setting. |
| **Engine and tools** | `umml` (CLI) and `umml-mcp` (MCP server) share the engine with the window. Preparation maps source bundles through the encrypted metadata database and reports a stale key instead of working around it. Read-only checks include `preflight`, `health`, `selftest`, `usage` and `status`. Linux ships the CLI and MCP server only. |

The Rust suite has **222 passing tests** (1 ignored), clippy is clean, and the C runtime is linked statically.

**Not in the Rust engine yet.** Package option groups, custom load order, the creator workspace and
the read-only veteran roster tools remain in the frozen Python manager. The Rust engine refuses
option groups instead of silently defaulting them. The window checks for newer files of installed
mods, not for a newer version of itself.

## Rust vs. the Python reference

| | what it is | state |
|---|---|---|
| [`rust/`](rust/README.md) | the engine that ships today: CLI, Windows window, MCP server | **`0.2.13`** — install this. Windows x64, Global; Linux CLI and MCP |
| the Python manager at the repository root | the original manager, kept as the **behavioural oracle** | frozen at `0.2.0~alpha22` |

The Python build is not abandoned. It decides what the Rust build must do in the situations nobody
documented, and it still ships for Linux, where the Rust window does not exist yet. Its creator
workflows and veteran data tools have not moved to Rust.

## Python manager (frozen reference)

The Python manager at the repository root is frozen at `0.2.0~alpha22` (display version
`0.2.0-alpha.22`). It is not the Windows/Global build to install. Its features, workflows, downloads,
GameBanana behavior and Community Test programme are in
[`docs/PYTHON_LEGACY.md`](docs/PYTHON_LEGACY.md).

Current packages are `umml-manager_0.2.0~alpha22_amd64.deb` (Debian),
`umml-manager_0.2.0-alpha.22_x86_64.AppImage` and `umml-manager_0.2.0-alpha.22_win64.zip` (Windows
portable). See the [Alpha22 release notes](docs/releases/0.2.0-alpha.22.md),
[Testing and feedback](docs/TESTING_AND_FEEDBACK.md) and the
[Community Test programme](docs/PYTHON_LEGACY.md#community-test-programme). The Python manager's
**Settings → Create support bundle** produces a privacy-scrubbed archive for a test report. The
preserved original UMML compatibility layer remains `1.5.0-linux.6`; it is neither manager's version.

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

## What I want from this

I want to send someone a link. They install it, their mods work, nothing breaks.

The Rust build is what you download. The Python manager stays around as the oracle for the question
"what did the old one do here?", and it has answered that more than once.

Discover needs to work without anyone thinking about it. The covers load on the first try. Adult
content stays behind the catalogue's NSFW flag unless you ask for it. SmartScreen still warns people, and on some machines it
blocks them. A certificate is the honest fix; an explanatory paragraph does not stop a block from
happening.

Most of my testing happens on machines that are not mine, and that is where the worst bugs came
from: a clean Windows without the C runtime, unsigned files refused by policy, a log reporting
success while the covers were blank. All three appeared the moment the program ran somewhere new.
[`docs/STATUS.md`](docs/STATUS.md) keeps the measurements and the traps already paid for.

I keep studying what I built. [`docs/ENTENDENDO_O_PROGRAMA.md`](docs/ENTENDENDO_O_PROGRAMA.md) is
seventeen chapters written to be listened to, and it doubles as a check that I can still explain the
code.

## What I won't do

- I won't port a Python feature just because it exists. The old build is the oracle for behaviour, and
  that is a different job from a checklist of work.
- There will be no web browser inside the manager. The window shows data from a provider's API and
  draws it with our own HTML. Third-party scripts do not get to run next to something that writes into
  a game folder.
- I won't ask you to configure what the program can find on its own. Detection is evidence, not a
  question to ask first.
- I won't promise a filter that cannot exist. Adult content is flagged by whoever uploaded it; the
  feature documentation says so instead of claiming a classifier that gets it right every time.

## Documentation

| Set | Links |
|---|---|
| **Rust engine** | [`rust/README.md`](rust/README.md) · [Understanding the Program](docs/ENTENDENDO_O_PROGRAMA.md) · [Surfaces](docs/SURFACES.md) · [WebView themes](docs/WEBVIEW_THEMES.md) · [UI review](docs/revisao-ui.md) · [Signing](docs/SIGNING.md) · [Status](docs/STATUS.md) · [Linux](docs/LINUX.md) |
| **Frozen Python manager** | [`docs/PYTHON_LEGACY.md`](docs/PYTHON_LEGACY.md) |
| **Project and contribution** | [Documentation index](docs/README.md) · [Contributing](CONTRIBUTING.md) · [Testing and feedback](docs/TESTING_AND_FEEDBACK.md) · [Third-party notices](NOTICE.md) |

## Development

The Rust engine is where new work happens. From the repository root:

```powershell
cd rust
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo build --release --bin umml_ui
```

Requirements are Rust stable with the MSVC toolchain and Windows 10/11 with WebView2 for the
window. [`rust/README.md`](rust/README.md) lists the packaging commands, the test layers and the
order to read the modules. The Python manager is frozen; its development checks are in
[`docs/PYTHON_LEGACY.md`](docs/PYTHON_LEGACY.md#development-checks).

## Repository layout

| Area | Purpose |
|---|---|
| [`rust/`](rust/) | the Rust engine: core modules, CLI (`umml`), window (`umml_ui`), MCP server (`umml-mcp`), tests and fixtures |
| [`ui/`](ui/) | the window's front end: HTML, CSS and JS, compiled into `umml_ui` |
| `umml_manager/` | Python manager: library, providers, inspection, profiles, UI, resolver, deployment, diagnostics, support reports |
| `docs/` | player, creator, testing, release, architecture, packaging, safety and roadmap documentation |
| `tests/` | synthetic regression, failure-injection, GUI, package, privacy and platform tests |
| `scripts/`, `packaging/` | Windows, Debian, AppImage, source-install, metadata and release tooling |
| `UMML.py`, `UMML_core.py`, `umml_autodetect/` | original UMML compatibility layer and reusable upstream-derived behavior |
| `umml_runtime/`, `runtime_bridge/` | optional experimental runtime protocol, kept outside ordinary mod deployment |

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
