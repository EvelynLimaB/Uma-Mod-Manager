# Port specification — player-side manager, Global server

Status: agreed · Date: 2026-12-08
Reference implementation: this repository (`0.2.0~alpha22`, `main` at `4fd82f4`).

This document is the contract a Rust implementation must satisfy. It is derived
from observed behaviour, not from reading the Python source: the Python build is
an oracle, not a template. Where a rule below cites a line, the citation is
evidence for the rule, not an instruction to copy the code.

## 1. Scope

In scope: detecting a Global (Steam) installation, importing a mod archive,
preparing it, resolving a profile, applying it to the game data directory,
restoring vanilla, recovering an interrupted transaction, browsing and
downloading from the GameBanana Global catalogue.

Out of scope for v1: creator workspace and Studio, Veteran Roster, the legacy
UMML compatibility layer, JP/TW/KR regions as first-class targets, runtime
injection, any in-game overlay.

Linux must run, not be polished: one supported distribution, no bundled browser
engine (see §10).

Option groups (`option_groups`) are recorded but **not resolved** in v1: a
profile that selects a variant is refused rather than deployed with the default
selection. Silent substitution — looking successful while installing different
bytes — is the failure that rule prevents. A profile with no selection deploys
the default set, which `files` already represents.

## 2. Method: behaviour as oracle

A fixture is a directory:

```
input/              template tree (manager root and synthetic game tree)
command.json        operation, profile, process-check policy
expect/result.json  fields of the returned result
expect/tree.json    relative path -> sha256 of the target after the run
expect/state.json   structural assertions (e.g. transactions cleaned)
```

Placeholders `{{DAT}}` and `{{TARGET_ID}}` are substituted before a run. Two
rules learned the hard way while building the first fixture:

1. Substitution into file contents must be **JSON-escaped**. A Windows path
   contains backslashes; inserted raw into a JSON string it produces invalid
   JSON, and the engine reports an unreadable journal. Substitute the escaped
   form into contents and the raw form into path components.
2. The harness computes `{{TARGET_ID}}` as an **input**, never as an assertion.
   If it computes wrongly, the transaction is ignored and recovery does not
   happen — the failure is loud, not silent.

Fixtures drive the engine, not the CLI. The CLI's `apply` hard-wires the real
process check, so every fixture would fail on a machine with the game open.

## 3. Data root layout

| Path | Contents |
|---|---|
| `mods.json` | registry, schema version 2 |
| `profiles.json` | profiles, schema version 2 |
| `settings.json` | settings, schema version 1 (`dat_path`, `meta_path`, region…) |
| `active.json` | current deployment state, schema version 2 |
| `baseline/` | vanilla baselines, per target |
| `transactions/` | durable journals and snapshots |
| `locks/` | advisory lock files |
| `sources/`, `prepared/`, `workspaces/` | immutable imports, prepared caches, creator drafts |

A document whose `version` exceeds what the build supports must fail closed; it
must never be silently upgraded or discarded. Corrupt documents are quarantined
(`*.corrupt-<stamp>`), not deleted.

## 4. Target identity

```
target_id = hex(sha256(utf8(canonical_dat_path)))[:20]
```

`canonical_dat_path` is the resolved absolute path of the game data directory.

Test vector (pure string, no filesystem access):

```
target_id("/fixture/game/Persistent/dat") == "6372e5015373c3558c7f"
```

**Port trap.** On Windows, Rust's `std::fs::canonicalize` returns a path with a
`\\?\` prefix, which changes the hash and breaks compatibility with existing
libraries and journals. Strip the prefix (or use `dunce`) and verify this vector
on both platforms.

`target_id` binds state to one installation. Reusing `active.json` or a baseline
against a different target must fail closed.

## 5. Game target safety

Relative paths are normalised as POSIX. Rejected: absolute paths, drive prefixes,
empty segments, `.` and `..`, NUL. Every resolved parent must remain beneath the
declared root; a symlink leaf is rejected. Tree walks reject symlinks, devices,
sockets and FIFOs, and enforce limits (100k entries, 32 GiB).

Writes are atomic: regular-file check, temporary file in the destination
directory, fsync, `os.replace`.

## 6. Transaction protocol

Phases, written to `transactions/apply-<target_id>-<id>/journal.json`:

```
snapshotting -> applying -> committed
```

- `snapshotting` is written before any snapshot. A crash here cannot have
  modified the game; recovery deletes the transaction.
- `applying` is written after every snapshot exists and **before** the first
  mutation. It is the durable licence to roll back.
- `committed` is written after `active.json`.
- The journal records `version`, `transaction_id`, `target_id`, `dat_path`,
  `phase`, and `manifest` (`relative -> {existed, sha256}`).
- A transaction whose `target_id` does not match the current target is a hard
  error, not a skippable one.
- Recovery for `applying`/`committed` rolls the manifest back, verifying each
  snapshot hash, and removes the transaction. Any rollback failure raises.

## 7. Vanilla baselines

A baseline is captured from the live target, its digest recorded, and verified
before every use. If the live file already matches the mod and no baseline
exists, the manager must **refuse to adopt it** as vanilla.

A baseline is scoped to `(target_id, metadata_fingerprint)` so the manager can
say which installation and which game version it came from. That scope is used
for diagnosis and for prepared-data staleness, and `Baseline::verify` still
returns `VerifiedBaseline` for paths that require a full match.

**Undo is gated on ownership, not on version.** A restore is allowed when the
file on disk is the file the manager installed (`active.json` records its
digest) and the baseline belongs to this installation (`target_id`). The
metadata fingerprint is deliberately not consulted: the game rewrites `meta` on
launch, and refusing to undo a broken install because of that is the worst
failure mode — observed in the field, not hypothesised.

`fixtures/stale-baseline` covers the drift case (undo succeeds);
`fixtures/externally-changed` covers the refusal (the live file is not ours).
The type system guarantees the check was not skipped; the fixtures prove it
rejects what it should. Neither replaces the other.

## 8. External change protection

Before mutation, live targets are compared against the active ownership manifest;
a mismatch blocks deployment. The comparison is repeated after the final process
check and immediately before the first write. A change detected after snapshot
capture blocks even forced recovery and is preserved.

## 9. Archives

Required formats: **zip, 7z, rar**. Measured on the Global hub (2026-12-08):
31 zip, 8 seven-zip, 2 rar across 41 files, 0 HTML — a quarter of the catalogue
is unusable by a zip-only importer. RAR decompression is proprietary: confirm the
licence position before shipping it; 7z is unencumbered.

Extraction is bounded (8 GiB, 20k entries), rejects traversal and case-fold or
Unicode collisions, rejects symlinks and special files, and commits atomically.

## 10. Process check

Apply must refuse while the game is running, and must fail closed if process
state cannot be determined. On Windows the reference implementation shells out to
`tasklist` and parses CSV, including a locale-dependent numeric separator — the
port should query the OS directly instead.

The check must be **injectable** for tests. Without an injection point the entire
corpus fails on a machine with the game open.

## 11. CLI surface

Commands required: `import <path>`, `prepare`, `profile <name> [mods…]`,
`plan <profile>`, `apply <profile> --dat <path>`, `restore`, `diagnose`,
`doctor`, `list`.

Exit codes: `0` success, `1` unexpected error, `2` a handled store error.
Messages are part of the contract only where a fixture freezes them.

## 12. UI boundary

- The main window loads only local assets. No remote content, ever.
- A Content-Security-Policy is set. `csp: null` is not acceptable here: the
  window has commands that write to the game directory.
- Backend commands are allow-listed and validate their inputs in Rust.
- No local HTTP server and therefore no port, token or Origin problem.
- User theming is a directory of CSS files plus an enabled list in settings;
  the backend concatenates and injects them. Nothing in the UI depends on a
  third party's DOM.

## 13. Non-goals

Feature parity with Hachimi (that is a loader, not a manager) · translation/hook
work · the legacy UMML Studio · daemon-mode extractor integration.

## 14. Compatibility, diagnosis and blame

Two questions, different guarantees.

**Attribution is exact.** `active.json` records, per managed path, the owning mod,
its version, the installed digest and the profile that applied it; the journal
records when. "Who owns this file" is a lookup, never a guess.

**Detection of an incompatible mod is partial.** Three signals, cheapest first:

1. Fingerprint drift: the mod was prepared against a metadata fingerprint that is
   not the current one. Already recorded, cheap, and only a candidate.
2. Orphaned target: a path the mod replaces no longer exists in the current
   metadata database. This is proof that the game changed its layout, and it
   needs one query against the table preparation already reads.
3. Bundle self-check: compare asset names and types inside the mod bundle with
   the vanilla bundle of the same version. Expensive, requires Unity parsing, and
   deferred until 1 and 2 are shown insufficient.

Visual correctness is not knowable from the manager. That is what structured
reports are for, and the report must carry the blame data to be actionable.

**Manifest declaration.** A package may declare the game version it was built
against (`compatibility: { metadata_fingerprint: "..." }`). When present the
comparison is exact and enforced at apply time: a package whose declared
fingerprint differs from the installed game is refused before any write. When
absent the manager reports "compatibility not declared" and accuses nobody: a
historical mod is not malicious for being unsigned.

**Triage.** Orphaned target means the game changed. Target present but declared
version stale means the author has not updated. Everything consistent yet the
asset looks wrong means a manager bug that a fixture should have caught.

**`diagnose` operation.** Read-only, and it must never write to the game. Per
managed path it reports owner, mod version, installed digest, prepared-against
fingerprint, current fingerprint, orphan status and the last apply timestamp.

The target-existence check is injected rather than hard-wired, so the logic is
testable without a metadata database; the production implementation reads the
metadata table through the same path preparation uses.

## 15. Open questions

- Where the Python build must remain the oracle after it stops being maintained.
- Whether RAR support is legally acceptable for redistribution.
- Data migration: reading an existing Python data root into the Rust manager.
