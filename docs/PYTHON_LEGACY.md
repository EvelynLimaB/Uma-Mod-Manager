# Python manager (frozen reference)

The Python manager at the repository root is frozen at `0.2.0~alpha22` (display version `0.2.0-alpha.22`). It is the original manager, kept as the **behavioural oracle** for the Rust engine and still shipped for Linux, where the Rust window does not exist yet. It is not the Windows/Global build to install; for that, use the [Rust release](../README.md#install-windows-global).

## Reference documents

- [Alpha22 Community Test notes](releases/0.2.0-alpha.22.md)
- [Testing and feedback](TESTING_AND_FEEDBACK.md)
- [Player guide](../MANAGER_README.md)
- [Mod creator guide](MOD_CREATOR_GUIDE.md)
- [Package manifest reference](MANAGER_MOD_MANIFEST.md)
- [GameBanana provider](GAMEBANANA_PROVIDER.md)
- [Release process](RELEASE_PROCESS.md)
- [Project vision](PROJECT_VISION.md)
- [Architecture and safety boundaries](MANAGER_ARCHITECTURE.md)
- [Branding and compatibility identifiers](BRANDING_AND_COMPATIBILITY.md)
- [Third-party notices and lineage](../NOTICE.md)
- [Documentation index](README.md)
- [Contributing](../CONTRIBUTING.md)

## Legacy player features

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

## Creator features

- Create clean package workspaces instead of mystery folders and manual hash surgery.
- Inspect authored Unity source bundles and map them to the final game targets they own.
- Support one source bundle expanding into several final targets.
- Suggest likely models, textures, audio and costume targets when the bundle gives evidence for them.
- Edit package identity, affected characters, dresses, parts, regions, dependencies, incompatibilities, relative load order, tags, and compatibility notes through normal controls.
- Define profile-scoped single-choice and multi-choice variants for character, dress, colour, audio, quality, or optional components.
- Import edits as new immutable versions instead of rewriting the original package.
- Preserve an advanced manifest editor for cases the guided UI cannot express yet.
- Keep original UMML tools available through a guarded compatibility Studio while native workflows replace them.

## Read-only Uma data tools

The Veteran Roster workspace reads validated JSON from community exporters in the `umadump` / `UmaExtractor` family — tools that dump the game's own data files. It keeps cleaned snapshots with provenance and integrity metadata, rejects unrelated output, searches and inspects records, and exports JSON or CSV.

Alpha22 adds readable evaluation ranks (`S`, `S+`, `SS`, and higher tiers), `G–S` aptitude grades, corrected factor rarity resolution, `Lv N` skill acquisition levels, local-first portrait extraction, cached/preloaded costume portraits, retractable workspace panels, focus mode, filters, comparison, and shortlist tools.

Cached artwork and portraits found in the user's installed game may load automatically. New HTTPS artwork requests are never started by opening or scrolling the roster; they require **Load portrait online** or **Load all portraits online**. Local game databases and bundles are opened read-only, and all generated PNGs stay inside the Manager cache.

Supported provider families include:

- `rockisch/umadump`, the original classic `data.json` lineage;
- `NECOtype/UmaExtractor`, xancia's compatible fork, and related classic-format tools;
- `Werseter/umadump 2.0`, including `trained_chara_data.json`.

Uma Mod Manager credits and launches user-supplied external tools, but does not bundle projects that lack a compatible declared license.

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

The detailed workflow is in [Mod creator guide](MOD_CREATOR_GUIDE.md).

## Downloads

Permanent Community Test builds are published as GitHub prereleases after exact-head validation:

- [Community Test release workflow](https://github.com/EvelynLimaB/Uma-Mod-Manager/actions/workflows/manager-testing-release.yml)
- [Testing and feedback](TESTING_AND_FEEDBACK.md)
- [Alpha22 release notes](releases/0.2.0-alpha.22.md)

Technical package and command identifiers remain `umml-manager` for upgrade compatibility. See [Branding and compatibility](BRANDING_AND_COMPATIBILITY.md).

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

## Community Test programme

Alpha22 is designed to collect reproducible player and creator feedback. The release contract provides:

- one exact version across Windows, Debian, AppImage, AppStream, and Git tags;
- SHA-256 checksums for every published package;
- an explicit platform and workflow test matrix;
- a structured **Testing feedback** issue form for successful, partial, and failed passes;
- a privacy-scrubbed support archive through **Settings → Create support bundle**;
- known limitations and rollback guidance in every Community Test release note;
- a prerelease workflow that refuses version drift and refuses to replace published artifacts silently.

Read [Testing and feedback](TESTING_AND_FEEDBACK.md) before using a test build.

## GameBanana download behavior in alpha22

The Manager first attempts the API-supplied HTTPS file transfer. If GameBanana returns a browser-only HTML page instead of archive bytes, the Manager opens that selected file URL in the default browser and waits for the completed matching archive in the normal Downloads directory.

The browser-assisted bridge rejects partial files, symlinks, unrelated archives, and mismatched size/MD5 data. It is an interim compatibility path. Official `uma-mod-manager:` protocol / Remote Install integration is planned as the long-term replacement.

See [GameBanana provider](GAMEBANANA_PROVIDER.md) for details and the `UMML_GAMEBANANA_DOWNLOAD_DIR` override.

## Development checks

The Python manager is frozen, but its checks remain runnable:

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

Windows contributors can use the equivalent PowerShell virtual-environment activation and run the same Python checks. Native Windows packaging is validated in its own workflow.
