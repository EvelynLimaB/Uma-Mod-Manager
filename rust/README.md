# The Rust engine

This crate is the rewrite of the manager: player-side, Windows and Global first.
The Python tree at the repository root is the **reference build** and is frozen —
it is the behavioural oracle, not the thing being developed.

If you are here to study it, read in the order below. If you are here to change
it, start with "Adding a feature" at the end.

## Build and run

Requirements: Rust stable with the MSVC toolchain (the encrypted SQLite is compiled
by `build.rs` through `cc`), and Windows 10/11 with the WebView2 runtime for the
window.

```powershell
cd rust
cargo test                                   # 139 unit + 2 CLI + 19 + 6 adversarial + 4 MCP
cargo build --release --bin umml             # CLI
cargo build --release --bin umml_ui          # window
cargo run --release --bin umml_ui -- --ui ..\ui     # opens the window
cargo run --release --bin umml -- help       # command list
```

The manager folder defaults to `%LOCALAPPDATA%\UMML Manager`; everything the program
writes lives there (sources, prepared, baselines, active.json, logs).

Packaging (binaries + ui + README in one zip):

```powershell
pwsh -File scripts/package.ps1          # dist/umml-<version>-windows-x64-unsigned.zip
pwsh -File scripts/build-installer.ps1  # dist/umml-<version>-windows-x64-setup.exe (Inno Setup 6)
```

The UI is compiled into `umml_ui` (`include_bytes!`), so the binary runs alone; the
optional `--ui <folder>` points it at a folder for live front-end work. Until a
certificate exists the zip carries an `-unsigned` suffix, and the package contains
`SHA256SUMS.txt`; the hash of each asset is published next to it. With `-Sign` and a
certificate the suffix disappears (see `docs/SIGNING.md`).

## Reading order

The order is "danger first": the modules that can damage an installation, then the
ones that decode, then the surfaces.

| # | file | one-line invariant |
|---|---|---|
| 1 | `src/target.rs` | a target identity is `sha256(canonical dat path)[:20]`, never invented |
| 2 | `src/safety.rs` | a relative path cannot leave its root, and Windows names that are not files are refused |
| 3 | `src/scope.rs` | `(target, metadata fingerprint)` identifies one installation state |
| 4 | `src/journal.rs` | a transaction is `snapshotting → applying → committed`, and nothing else |
| 5 | `src/recovery.rs` | an interrupted transaction is rolled back with digests checked twice |
| 6 | `src/deploy.rs` | capture once, restore only what we own, verify before writing |
| 7 | `src/baseline.rs` | a baseline restores into this installation, regardless of game version |
| 8 | `src/apply.rs` | one writer at a time; claims install, unclaimed actives restore |
| 9 | `src/claims.rs` | a profile becomes claims, and two mods on one target is a blocker |
| 10 | `src/import.rs` | packages are copied into an immutable destination, under caps |
| 11 | `src/meta.rs` | the encrypted database maps asset path → bundle; a stale key is reported |
| 12 | `src/bundle.rs` | a UnityFS bundle yields its asset name, and a hostile one cannot panic |
| 13 | `src/prepare.rs` | bundle + metadata + XOR → the bytes the game expects |
| 14 | `src/library.rs` | every source bundle becomes a prepared target, or is reported |
| 15 | `src/provider.rs` | the catalogue is data; search is a different endpoint than browsing |
| 16 | `src/install_detect.rs` | the game is found by looking (registry, libraryfolders, usual paths) |
| 17 | `src/ui_api.rs` | the full command surface as typed functions |
| 18 | `src/ui_bridge.rs` | the same surface over JSON, plus the read-only audit |
| 19 | `src/bin/*.rs` | `umml` (CLI), `umml_ui` (window), `umml-mcp` (stdio server) |

`src/lib.rs` is the table of contents.

## Why the invariants look like this

- **Undo is gated on ownership, not game version.** The game rewrites `meta` on
  launch, so anything gated on it refuses to undo exactly when it is needed.
  `active.json` records the digest of every file we wrote; a file that no longer
  matches was not ours to touch.
- **A baseline is captured once.** Refreshing it is explicit; doing it as a side
  effect of an apply would store mod bytes as "vanilla".
- **The game refuses to be written while it runs**, and the same check exists in
  the CLI, the window and MCP.
- **Caps are injected** (`import::Caps`) instead of read from constants, so a test
  can exercise the limit without creating twenty thousand files.
- **Option groups are refused, not defaulted.** Silently applying a different
  variant than the user selected is worse than saying no.

## How it is verified

| layer | command | what it proves |
|---|---|---|
| unit + integration | `cargo test` | behaviour on crafted inputs |
| adversarial | `cargo test --test adversarial --test adversarial_deep` | the code refuses to escape, panic or trust garbage |
| journey | `pwsh -File ..\scripts\user-journey.ps1` | an empty folder becomes an installed, planned, deleted mod |
| mutations | `cargo mutants --file src/safety.rs` | the suite depends on those lines doing their job |
| clean machine | `pwsh -File ..\scripts\verify-clean-machine.ps1` | installs and starts on a fresh Windows Sandbox (no VC++ redist, default Defender) |
| audit | `umml selftest` | read-only check of a real library |

`fixtures/` holds six behaviour fixtures (interrupted recovery, stale baseline,
externally changed file, orphaned target, declared incompatibility, blocked option
groups). They exist because the Python build is the oracle: the Rust one is judged
by behaving the same on these situations, not by translating its source.

Known limits: `cargo-fuzz` needs libFuzzer, which does not run on Windows, so
fuzzing is absent on purpose. Six mutants are documented as equivalent in
`.cargo/mutants.toml`, each with a reason.

## Adding a feature

The window, the CLI and MCP share one dispatcher (`ui_bridge::handle`). A new
capability is usually four small edits:

1. a typed function in `ui_api.rs` (or an existing one);
2. a case in `ui_bridge::handle`;
3. a CLI verb in `bin/umml.rs` and, if it changes anything, an MCP tool in
   `bin/umml-mcp.rs` marked `write: true`;
4. a test that fails without the change.

Keep the rule that got this far: the surface that produces is not the surface that
grades. And if a change can lose a user's mod, the failure has to leave the disk in
the state it was.

## Where the traps are written down

`docs/STATUS.md` is the handoff: environment, commands, what the field proved, and
the traps already paid for — including the Windows policy that refuses to execute a
copy of an unsigned build on this machine.
