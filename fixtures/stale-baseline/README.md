# Fixture: stale-baseline (undo after metadata drift)

Taken from a real incident. A mod was installed, then the game rewrote its
metadata on launch — which it does without any patch. The manager's undo must
still work: a restore gated on the metadata fingerprint leaves the user with a
broken game and no way back.

## What is asserted

| assertion | value |
|---|---|
| the restore | **succeeds** |
| `dd/recover` after the run | the vanilla bytes captured before installing |
| the ownership check | the live file still matches `expected_installed` |

## The rule this encodes

> Undo is gated on **ownership**, not on version.

A restore is allowed when the file on disk is the file the manager installed
(`active.json` records its digest) and the baseline belongs to this installation
(`target_id`). The metadata fingerprint is not consulted: it changes on its own.

The refusal case lives in `fixtures/externally-changed`: same setup, but the live
file is not ours, so undoing would overwrite something else.

## Running

```bash
python fixtures/stale-baseline/build.py
cargo run --manifest-path rust/Cargo.toml --bin fixture_runner -- fixtures/stale-baseline
```
