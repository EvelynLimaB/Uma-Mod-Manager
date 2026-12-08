# Fixture: stale-baseline

Freezes the rule that a vanilla baseline is scoped to the installation **and the
game version**. The fixture reproduces the exact moment that used to be
dangerous: a mod was installed under metadata v1, the game updated, and the live
asset is now the new vanilla.

## What is asserted

| assertion | value |
|---|---|
| the restore operation | **fails** with an error containing `different game version` |
| `dd/recover` after the run | unchanged (`new-vanilla-after-patch`) |

The second row matters as much as the first: a refused restore must not write
anything. Silently copying the old vanilla over the new game is the failure this
fixture exists to prevent.

## Why the type system is not enough on its own

`Baseline::verify` makes the stale path unreachable from code, but a type cannot
prove that the *check itself* recognises a patched game. Only a fixture can.

## Running

```bash
python fixtures/stale-baseline/build.py
cargo run --manifest-path rust/Cargo.toml --bin fixture_runner -- fixtures/stale-baseline
```
