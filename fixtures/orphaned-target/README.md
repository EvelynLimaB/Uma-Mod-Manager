# Fixture: orphaned-target

Freezes the diagnosis rules: attribution is a lookup, compatibility detection is
partial, and the manager must not invent certainty.

## What is asserted

| assertion | value |
|---|---|
| the path is attributed to a mod | `sukumizu-costume` v`1.2` |
| the path is gone from the current metadata | `orphaned` |
| the game tree | unchanged (`diagnose` is read-only) |

The attribution comes from `active.json`. The orphan verdict comes from the
injected metadata index, which the fixture supplies as a list — the production
implementation queries the same metadata table preparation already reads.

## Why "orphaned" matters

Three triage outcomes, and this fixture covers the first:

1. **orphaned** — the game changed its layout; the mod needs an update.
2. **present, declared version stale** — the author has not updated.
3. **everything consistent and the asset still looks wrong** — a manager bug.

Only the first is provable from the manager today, and only for paths it can
check against the metadata it already reads.

## Running

```bash
python fixtures/orphaned-target/build.py
cargo run --manifest-path rust/Cargo.toml --bin fixture_runner -- fixtures/orphaned-target
```
