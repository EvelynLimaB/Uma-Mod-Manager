# Status — 2026-12-08

Handoff for the next session. Facts here were verified on the date above; do not
trust memory over this file.

## Snapshot

| item | value |
|---|---|
| branch | `main` at `f43b4ef`, working tree clean, remote in sync |
| Rust | `rust/` crate, 51 tests, 5 behaviour fixtures |
| Python | frozen except the dev toggle and the `compatibility` field |
| GUI | running from source, pid 17320, `UMML_ENGINE=rust` |
| game | **not running** at the time of this snapshot |
| library | `%LOCALAPPDATA%\UMML Manager` — `active.json` empty, 4 baselines |

## What the Rust engine does today

| module | responsibility |
|---|---|
| `target` | `TargetId` = `sha256(canonical dat path)[:20]`, with the Windows `\\?\` trap handled |
| `safety` | relative-path normalisation, `path_under`, file hashes, atomic copy and atomic write |
| `journal` | phases `snapshotting → applying → committed`; snapshot digests round-trip the reference format |
| `recovery` | rolls back an interrupted transaction, deletes `snapshotting`, isolates other targets |
| `scope` | `(target_id, metadata_fingerprint)`, read only from a real installation |
| `baseline` | scoped baseline, `VerifiedBaseline`, `restore` gated by type |
| `deploy` | capture/restore on disk, ownership check in the restore path |
| `diagnose` | read-only attribution and orphan detection, injected metadata index |
| `claims` | reads the reference library (`mods.json`, `profiles.json`, prepared paths); a profile that selects option groups is refused instead of silently defaulted |
| `meta` | encrypted metadata via SQLite3MC; key from configuration, not code; asset path → `(bundle, key)`; a stale key is reported as such |
| `bundle` | AssetBundle name from a UnityFS bundle, variant suffix stripped; `.resS` entries skipped because the crate panics on them |
| `prepare` | source bundle → metadata → target path and key → rolling XOR from byte 256 → prepared bytes; verified byte-identical to the reference cache |
| `import` | folder / zip / 7z into `sources/<id>/<version>`; immutable destination, entry and byte caps, zip-slip refused |
| `library` | `prepare_mod`: decodes every source bundle into `prepared/`, records `files` and `prepared_path` in the registry |
| `apply` | `apply_empty` and `apply_claims`: snapshot, baselines, verified copy, journal, active state |
| `bin/umml` | `plan` / `apply`, `--json`, refuses while the game runs |
| `bin/fixture_runner` | materialises fixtures, runs operations, compares expectations |

Fixtures: `interrupted-recovery`, `stale-baseline`, `externally-changed`,
`orphaned-target`, `declared-incompatible` — all PASS in Rust.

## What the field proved

On 2026-12-09 the Rust engine did its first real in-game apply, from the window:

```
installed 7, restored 0, unchanged 8
active.json        15 files tracked · target 9930b3390fc124bb96c8
transactions/      empty (committed, no journal left)
```

The game booted and the mod is visible on the trainer screen. So the whole chain
— detect, install, prepare, plan, apply, baseline — ran end to end against the
real 15 GB client and produced an appearance change, not a crash. What the
screenshot does not prove is that every target rendered (one changed model does
not prove the other six) or that a race is stable.

The first real in-game test (2026-11-30) was the opposite: four bundles installed
and the game hung on the home screen, because the mod was authored for an older
build. Two design flaws were found and fixed then:

1. **Undo was gated on `sha256(meta)`.** The game rewrites `meta` on launch, so
   the restore refused to run exactly when it was needed. Undo is now gated on
   ownership: the live file must match the digest in `active.json`.
2. **Interrupted transaction appeared in production.** The reference engine
   recovered it on the next apply; the fixture that freezes this behaviour was
   validated by reality.

The reference build restored all four files byte-identically from baselines the
Rust wrote, which also proves the baseline format is compatible in both
directions.

### 2026-12-13, second run: apply recovered a client that had lost its mods

Reported from the user's own client with the installed `0.2.2` build: the mods were gone from the
game, and **Apply** put them back without re-importing or re-preparing anything. The same session
then reported the state through the command line:

```
$ umml status
game running | 13 file(s) written by this manager
```

That last line is the only measurement in this entry, and it is worth having: the manager knows how
many files it wrote (13), and only one of the two remaining files from the 2026-12-09 run is
accounted for. The count differed between the two entries (15 then, 13 now) and neither entry
records which profile was selected, so the difference is unexplained rather than interesting.

Still not proven here: that undo works (the game was already running, and restore was not exercised
in this sitting), that every target rendered, or anything about stability over time.

## Environment

```
repo      C:\Users\eve\AppData\Local\Temp\opencode\Uma-Mod-Manager
venv      %TEMP%\opencode\umml-dev-venv      (Python 3.14, requirements installed)
library   %LOCALAPPDATA%\UMML Manager
game dat  D:\SteamLibrary\steamapps\common\UmamusumePrettyDerby\
          UmamusumePrettyDerby_Data\Persistent\dat
game meta ...\Persistent\meta                 (80 MB, encrypted; key known)
decrypted ...\Persistent\meta_decrypted_<id>.db  (77 MB cache, 191k rows)
```

Commands:

```powershell
cargo test --manifest-path rust/Cargo.toml
cargo run --manifest-path rust/Cargo.toml --bin fixture_runner -- fixtures/<name>
rust\target\release\umml.exe selftest --manager "$env:LOCALAPPDATA\UMML Manager"
rust\target\release\umml.exe discover
rust\target\release\umml.exe install 638345 --manager <dir>
rust\target\release\umml.exe plan  --manager "$env:LOCALAPPDATA\UMML Manager" --profile Default --region global
rust\target\release\umml.exe apply --manager ... --profile ... --dat ... --meta ...
```

`selftest` audits the command surface the interface uses — same dispatcher, no
window, no clicking — and exits non-zero on any failure. Apply is excluded on
purpose: an audit must never write to the game.

GUI from source (dev only):

```powershell
$env:UMML_ENGINE="rust"; $env:UMML_RUST_BIN="...\rust\target\release\umml.exe"
& "$env:TEMP\opencode\umml-dev-venv\Scripts\python.exe" -m umml_manager.gui
```

## Spike result: prepare

Findings from the real bundle and metadata:

| question | answer |
|---|---|
| bundle format | `UnityFS` confirmed |
| prepared == source content? | no: `a.e` is a per-asset XOR key, sizes stay equal |
| how is a target addressed? | `meta.a.n` = asset path, `a.h` = 32-char target name, target path = `h[0:2]/h` |
| is the mod's asset name in the metadata? | **no** — the bundle must be parsed to learn the names that map |
| can Rust read the metadata? | only a decrypted copy; the original is encrypted (key is public in `UMML_core.py:395`) |

Prepare is: parse the bundle → read the AssetBundle `m_Name` → strip the
extension → look up `meta.a.n` → `(h, e)` → XOR-decode from byte 256 → write to
`h[0:2]/h`.

**Spike A: passed.** `unityfs 0.1.4` reads the real bundle and returns the
AssetBundle name
`sourceresources/3d/chara/head/chr1017_00/materials/mtl_chr1017_00_hair.a`. Its
stem maps to target `3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI` in `meta.a`. Applying the
XOR with the metadata key reproduced the reference prepared file **byte for
byte** (`sha256 cd5a056c4e455803…`). The crate panics on `.resS` entries, so
non-serialized entries must be skipped.

**Spike B: open.** `meta` is encrypted. `sqlite3mc-src` exists on crates.io, so
this is a build task rather than a dead end: try `rusqlite` with
`bundled-sqlcipher` first, otherwise link the sqlite3mc amalgamation.

Verdict: prepare is feasible in Rust, roughly **2–3 weeks** including the
metadata cipher and the importer — no longer an unknown.

## Technical choices, audited (2026-12-08)

| choice | verdict | why |
|---|---|---|
| SQLite3MC via `sqlite3mc-src` + `cc` in `build.rs` + manual FFI | **keep** | no mature Rust wrapper exists: rusqlite's `bundled-sqlite3mc` PR is open since 2025-08 and was declined upstream; the crates.io `libsqlite3-hotbundle` bundles plain SQLite; `walletkit-sqlite` is coupled to its own on-disk format |
| `hexkey` in the SQLite URI | **confirmed** | officially supported by SQLite3MC (`config_uri`), not an improvised trick |
| `unityfs 0.1.4` for the AssetBundle `m_Name` | **keep** | MIT, active, and the only crate that read the real bundle; `unity-bundle` refuses anything that is not 2019.4; `unity-asset-bundle` and `unitypy-rs` do not exist |
| the `.resS` panic | **ours to handle** | the crate's repository has zero issues (open or closed). Skip non-serialized entries and report upstream with a repro |
| if the crate hits a limit | evaluate later | `unity-rs-core 0.6.3` and `rabex 0.3.3` (the latter documents an `AssetBundle { m_Name }` example) |

Independent confirmation of the decoding algorithm: `uma-chibi-re` (MIT)
describes an **88-byte rolling XOR**; the derived key here is exactly 88 bytes.
Prior art for the mapping: `UmaViewer` (C#) reads the encrypted metadata the same
way, and `umamusu-translate/docs/data-layout.md` documents asset path → hash →
`dat/xx/HASH`. Licence caution: `uma-db-stuff` is AGPL (ideas only, no code);
`UmaViewer` has no detected licence (ideas, not code). **No public Rust project
reads this metadata** — this is not a reimplementation of an existing crate.

## Open questions

1. **Answered (2026-12-08):** the game opened normally after the vanilla restore.
   The round-trip is validated end to end — the mod was the problem, not the
   engine, and the engine's undo put the game back into a playable state.
2. Is the tested mod (`gamebanana-638345`) incompatible with the 30/11 build?
   Its page would say.
3. Spike A and Spike B verdicts.
4. Licence at the root of the lineage: accepted risk, recorded in `ROADMAP_GLOBAL.md`.
5. Releases are published from `release/<version>` branches; merge before
   announcing, or `main` drifts again.

## Spike result: UABE Mod Installer (resources.assets), 2026-12-22

A mod from GameBanana (id 665326, "UM:PD Dark Mode") is not a UMML package: the zip holds a
UABE Mod Installer executable (`EMIP` package). It targets
`UmamusumePrettyDerby_Data/resources.assets` - a Unity 2022.3 serialized file, not a bundle
in `Persistent/dat` - and replaces exactly one object: Texture2D `SteamPreIn_tex`, class 28,
pathID 105, 156 bytes in the current game build, with 4,194,436 bytes.

What was measured:

- the EMIP package was decoded from UABE's open source: magic, version 2, name/creator,
  a `ClassDatabaseFile`, one asset entry (type Assets), one `AssetModifierFromMemory`
  replacer for pathID 105.
- `resources.assets` was rewritten with UnityPy (`set_raw_data` + `save`): 870,098 objects
  before and after, object 105 with the new bytes, six unrelated objects hash-identical.
- the patched file was copied over the real one after a backup, the game was launched and
  the dark UI appeared with no crash.

So the manager could support this class of mod, and it does not need a Unity serialized-file
writer of its own if a helper is acceptable - but the engine is Rust-only by design, so
porting the serialized-file patch (object table offsets and alignment, header file size) is
the real work.

Implemented the same day:

- `emip.rs` reads the EMIP package (magic, strings, class database skipped by its header,
  asset entries, `AssetModifierFromMemory` replacers; anything else is refused, not skipped).
- `unity_assets.rs` replaces one object in a version 22 serialized file: parses header,
  types and the object table, writes the new bytes, shifts the offsets of later objects,
  updates the header file size; refuses class mismatch, missing object, overlap, type trees.
- `import` accepts a single-exe EMIP package with a synthesised manifest (id from the mod
  name, version 1).
- `prepare` patches the live game file and stores the result as target
  `@root/<path from the game root>` (the game root is three levels above `dat`); `apply` and
  `recovery` resolve that key with `safety::target_path`. Baselines, journals and restore
  work unchanged, because the prepared artifact is the whole patched file.
- `prepare_emip` reads `dat_path` from `settings.json` to find the game root.

Verified end to end through the CLI on the real game: import -> prepare (1 target,
136,106,056 bytes, object 105 equal to the package's) -> apply (installed 1, unchanged 13) ->
baseline equals the original file -> restore returns the original hash. 166 tests, clippy
clean.

## Metadata key: not a constant

The Global key rotates with every game maintenance. It was updated in Jul/2026
(UmaViewer PR #217) and the previous value broke tools that had it hard-coded
(issue #218). The key is derived: `GlobalDBKey XOR DBBaseKey[i % 13]`, and both
components are public.

**Consequence for the port:** the key must live in configuration, not in a code
constant. When the metadata cannot be opened, the manager must say "the game
updated; the metadata key needs updating" and read a user-editable key file,
rather than require a new build for every patch.

Confirmed against public sources (UmaViewer C#, `uma-chibi-re`, `UmaDecryptor`):
table `a` is `i,n,d,g,l,c,h,m,k,s,p` plus `e`; `e` is a per-bundle 64-bit key and
`e == 0` means unencrypted; the XOR starts at byte **256**; the keystream is
`base[(i % 88) >> 3] ^ key[(i % 88) & 7]` over `53 2B 46 31 E4 A7 B9 47 3E 7C FB`;
the target is `dat/h[0:2]/h` and the metadata `n` has no `.a` suffix.

Unverified: whether the `.a` suffix is universal, the meaning of column `s`, and
the full table inventory beyond `a` and `c` (`c` looks platform-related:
`//Windows`, `//Android`).

## UI

`ui/` is the visual contract: Library, Discover, Conflicts and Settings, no
framework and no build step, every colour behind a CSS variable so a user can
drop in a theme.

`umml_ui` opens a native window and serves `ui/` through an internal `umml://`
protocol: no HTTP server, no port, no token, every read confined to the UI
directory. Commands run on a worker thread and return through a tao user event,
so a download never freezes the window; each command is logged to stderr.

What a user gets, matching what other mod managers do:

| action | behaviour |
|---|---|
| enable/disable | checkbox per mod, per profile, written to `profiles.json`; select-all |
| install | catalogue card → download, import, prepare, enabled in the default profile |
| several files | the card asks which file instead of taking the first |
| import | native folder/archive dialog, then import **and** prepare |
| remove | two clicks, then deletes files + registry entry + profile references |
| restore | two clicks; every file the manager owns is put back from its baseline |
| plan | names the game asset behind each target, read backwards from the metadata |
| detection | Steam registry → `libraryfolders.vdf` → appmanifest → common folder scan → usual folders; fills only what is missing |
| add-ons | read-only markers at the game root (`cri_mana_vpx.dll`, proxy DLLs, `hachimi/`, plugins); Settings and `umml addons`; never read inside `_Data`, never modified |
| storage | size per mod, total, orphan cleanup |

Roadmap superseded: this is not Tauri. The shell is `tao` + `wry` directly,
because a wrapper that only needs a window and an IPC channel does not justify a
second runtime.

Verified by three layers, in order of what they can lie about:
`cargo test` (94), `ui?mock=1` in a real browser (checks, remove, import, file
picker, plan, apply against a stand-in bridge), and the native window against the
real library (IPC log: `settings_get`, `library_summary` with the profile).

Known gaps: no auto-apply on game launch, no mod ordering, no per-mod option
groups, no packaging yet.

## Test quality, measured

| layer | number | what it proves |
|---|---|---|
| unit + integration | 127 | behaviour on crafted inputs |
| adversarial (`tests/adversarial.rs`) | 19 | the code refuses to leave its root, panic, or trust garbage |
| deep adversarial (`tests/adversarial_deep.rs`) | 6 | concurrent writers, Windows device names, tampered baselines, poisoned journals, 7z caps |
| journey (`scripts/user-journey.ps1`) | 7 steps | an empty folder becomes an installed, planned, deleted mod |
| mutation (`cargo-mutants`) | 0 missed on `safety`, `import`, `claims`, `baseline` | the suite depends on those lines doing their job |
| clippy | 0 warnings | — |

Mutation testing went 26 missed → 15 → 12 → 0 across three rounds. The gaps it
found were real: the staging-folder name could become a mod id, a second version
could duplicate the registry entry, a single non-exe was reported as an installer,
the caps were only enforced where a test could not reach them (they are injected as
`Caps` now), and two error types could lose their message. Six mutants are
documented as equivalent in `rust/.cargo/mutants.toml` with the reason.

Fuzzing is not covered: `cargo-fuzz` needs libFuzzer, which does not run on Windows.

## Packaging

`scripts/package.ps1` builds the three binaries (`umml`, `umml_ui`, `umml-mcp`)
into a staging target directory and **moves** them into `dist/umml-<version>-windows-x64/`
along with `ui/`, `keys.json`, `SURFACES.md`, `Run.cmd` and a README. Moving
instead of copying is deliberate: on this machine a copy of an unsigned build is
often refused by Windows (`access denied`), while a file built or renamed in place
runs.

`scripts/build-installer.ps1` (Inno Setup 6) turns that folder into
`umml-<version>-windows-x64-setup.exe`: per-user install under
`%LOCALAPPDATA%\Programs`, Start Menu entry, optional desktop shortcut, uninstaller.
The UI is compiled into `umml_ui`, so the program does not need the `ui/` folder.

Verified: the setup runs silently, installs, the installed `umml.exe --version`
prints `umml 0.1.0`, and the uninstaller removes everything. The portable zip stays
as an alternative. Both assets and their SHA-256 lines are published by
`rust-release.yml` on a `rust-v*` tag.

## Next steps, in order

1. ~~Spike A~~ — passed: `unityfs` reads the real bundle and its `m_Name`.
2. ~~Spike B~~ — passed: SQLite3MC opens the encrypted metadata.
3. ~~Prepare~~ — implemented in `prepare.rs`; the acceptance test reproduces the
   reference prepared bundle byte for byte.
4. ~~Import~~ — done: folder, zip and 7z into an immutable destination, with
   traversal refused and the same entry/byte caps as the reference build.
5. ~~Install from the catalogue~~ — `umml install <id>` downloads, imports,
   prepares and enables; verified end to end with bytes matching the reference.
6. ~~UI~~ — wired to the core (see above).
7. Migration of the Python library, packaging, and an `umml-mcp` adapter (the
   bridge already speaks `{id, cmd, args}` → JSON, which is the protocol's shape).
8. **Release cadence: accumulate, do not tag per commit.** Decided on 2026-12-13. At that
   point `main` carried exactly one unreleased application change — the `status` verb in
   `bin/umml.rs` — with everything else since `rust-v0.2.2` being documentation and the
   narration pipeline, so a `0.2.3` for a single command was not worth a release.
   `Cargo.toml` and the README keep naming the *released* version, and `scripts/docs_audit.py`
   enforces that they agree. Bump both together when the tag is cut, not before.
   **Cut on 2026-12-22 as `rust-v0.2.3`** once the icon landed: the release carries the
   `status` verb and the icon in window, executable and installer, nothing else.
   **Followed the same day by `rust-v0.2.4`**, for two defects that were visible on screen:
   the console window opening beside the app (the binary was linked as a console
   application) and the status pills stretching to the height of the Play button.
   **And by `rust-v0.2.5`**: with no console of its own, each `tasklist` spawned by the
   5-second status poll got its own console window; child processes now run with
   `CREATE_NO_WINDOW` (`safety::quiet_command`).
   **And by `rust-v0.2.6`**: UABE Mod Installer packages (EMIP) are accepted as mods, and
   four auto-detection fixes landed (duplicate Steam roots, case-sensitive `installdir`,
   recorded `game_path` losing to detection, stale `meta_path` after the game moves).
   **And by `rust-v0.2.7`**: detection reads the sources the mature managers read
   (HKCU `SteamPath`/`SteamExe`, both HKLM `InstallPath` views, `steamapps` and `config`
   `libraryfolders.vdf` in old and new format, `config.vdf` `BaseInstallFolder_*`,
   `appmanifest_<appid>.acf` with `installdir` and the uninstalled flag, a `common`
   folder scan, the `Uninstall\Steam App <id>` entry, `UMML_GAME_DIR`), and
   `umml detect --explain` prints every root, library and manifest it looked at.
   **And by `rust-v0.2.8`**: Discover's Install failed with `timeout: global` because the
   API client's 20 s global deadline also covered file downloads, and GameBanana's file
   cache measured 20 s to first byte and 60 KB/s. Downloads now use their own client
   (connect 15 s, response and per-read 30 s, no global deadline), retry once, remove
   the partial file on error and report progress. Installs and updates go through one
   FIFO queue (`jobs::Queue`) instead of a thread per IPC message, so two clicks no
   longer write `mods.json` concurrently; `atomic_write` temp files carry a counter so
   two threads of one process cannot share a name.
   **And by `rust-v0.2.9`**: add-ons installed in the game folder (Hachimi Edge's
   `cri_mana_vpx.dll` + `hachimi/config.json` with `load_libraries` plugins, proxy DLLs
   `winhttp`/`version`/`opengl32`, Uma Stan plugin, `uma_recorder`) are detected read-only
   and listed in Settings and `umml addons`; the game's own `cri_mana_vpx.dll` under
   `_Data\Plugins\x86_64` is not a marker. A test proves apply/restore leave add-on files
   byte-identical. `atomic_write`/`atomic_copy_file` retry a Windows `MoveFileEx` that
   fails with access denied while another thread is mid-rename (flaky under the new
   concurrency test, now 6/6 runs).
   **And by `rust-v0.2.10`**: three read-only gates. (1) Launch preflight: before the
   Steam launch, every path in `active.json` is re-hashed against `dat/` (`umml preflight`,
   `umml launch --anyway`, `status.drifted_targets`); drift blocks the launch once and the
   second Play is the user's consent. (2) Prepared-mod receipt: `prepare` writes
   `receipt.json` (source tree hash, metadata fingerprint, prepare revision, files);
   `library_summary`, `plan` and `apply` treat a missing/mismatched receipt as stale
   ("needs prepare"), so a game patch invalidates old prepared outputs instead of
   installing them silently; `status.stale_mods` counts them. (3) Mod health:
   `health::diagnose` runs versioned rules (`stale-prepared@1`, `missing-target@1`)
   over every installed mod, enabled or not, with `Finding`/`NotCovered` separated and a
   `cache_key` over inputs; `umml health [--json]`. Mods prepared before 0.2.10 show
   `needs prepare` once until re-prepared.
   **`rust-v0.2.11`**: apply verifies the prepared receipt once per
   mod rather than once per target. Health shares each source tree hash between
   `stale-prepared` and the report cache key. Health and plan reuse the fingerprint
   from the open metadata handle, falling back to a separate fingerprint read
   if opening metadata fails. Plan also uses that handle for asset labels.
   **`rust-v0.2.12`**: the window uses a race-day theme inspired by Umamusume:
   cream/racing green/pink/gold in Light, deep green in Dark, and black/white
   High contrast. `--warn`, `--danger` and `--line-strong` are defined per theme;
   text pairs stay above 4.5:1 and control outlines above 3:1. The window gains
   a live System option (`prefers-color-scheme`), 12 px badges/help text and
   17 px section headings; Tk Light status colours were aligned to the same
   contrast floor.
   **`rust-v0.2.13`**: the window gets a loading-screen backdrop with 24
   original pastel horseshoes falling and turning slowly over a subtly
   tinted faceted ground; Light and Dark share geometry and motion, High
   contrast hides the backdrop, and pause/reduced motion stop it. Review
   fixes: keyboard-friendly mod rows, Remove disabled without selection,
   Clear search, Discover retry and stale-request guard, and Default stays
   visible in a fresh library.
   **`rust-v0.2.14`**: documentation-only release. README redesigned with a
   centered header and current Library screenshot, lean install steps, Rust
   capabilities separated from the frozen Python manager, and data-location
   and NSFW wording aligned with the engine. Python features, workflows,
   downloads, GameBanana behavior and development checks moved to
   `docs/PYTHON_LEGACY.md`; `docs/README.md` indexes it.

## Traps already paid for

- The Windows manager root is `%LOCALAPPDATA%\UMML Manager`, not `~/.local/share`.
- `meta` changes on game launch; never gate undo on it.
- A baseline without `metadata_fingerprint` is refused: fail closed on purpose.
- Fixture substitution must JSON-escape paths (a raw `C:\…` produces invalid JSON).
- `bash -n` on a Windows working copy fails on CRLF; validate the committed blob.
- The GUI strips `compatibility` on import unless it was started after the model
  change — restart it.
- JSON written by other tools may carry a UTF-8 BOM (PowerShell does); every
  reader goes through `safety::read_text`, which strips it.
- On this machine (2026-12-08), a *copy* of the built binary is refused by
  Windows with `ERROR_ACCESS_DENIED` while the same file built in place runs.
  Measured: not ACL, not path, not volume, not size, not name, not hash (a fresh
  build blocked as well); not AppLocker, SRP, IFEO or SmartScreen; Defender
  exclusions (path and Exploit Guard) and disabling Block At First Sight did not
  change it; `umml_ui.exe` and `fixture_runner.exe` built beside it ran fine.
  Escape used: build straight into the folder with
  `cargo build --target-dir <dir>`; cargo-produced binaries there run.
  Consequence for shipping: an unsigned 9.6 MB binary can be silently denied by
  a user's machine, with no message from our code. Code signing is the real fix.
- A clean Windows does not ship the Visual C++ redistributable. A dynamically linked
  CRT made `umml.exe` exit `0xC0000135` before running any of our code; measured in
  Windows Sandbox on 2026-12-13. Builds now use `-C target-feature=+crt-static`
  (`rust/.cargo/config.toml`), and `scripts/verify-clean-machine.ps1` reproduces the
  check in one command.
- Later the same evening the block widened: binaries that had run (including the
  package built from them) were denied on the next attempt, and a package unzipped
  into a fresh folder was denied in all three executables. So it is a verdict over
  time, not only about copies. `scripts/windows/Run.cmd` exists because of this: it
  starts the window and, when the launch fails, prints what happened and what to
  try instead of leaving the user with "access denied".
