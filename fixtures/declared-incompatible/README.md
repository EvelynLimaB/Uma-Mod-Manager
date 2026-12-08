# Fixture: declared-incompatible

A package can declare the game version it was built against. When it does, the
manager can refuse with certainty instead of installing and hoping.

## What is asserted

| assertion | value |
|---|---|
| the apply | **fails** with `built for another version` |
| `dd/recover` after the run | unchanged (`vanilla`) |

The second row is the point: the refusal happens **before** any write. Nothing is
snapshotted, nothing is installed, nothing is journaled.

## The manifest field

```json
"compatibility": { "metadata_fingerprint": "0e2454…" }
```

That value is the one the Manager already displays as *Prepared metadata*. A mod
author copies it when packaging against a known build.

## What this does not cover

Packages that declare nothing are not accused — a historical mod is not malicious
for being unsigned. For those, the only signals are an orphaned target (the path
is gone from the metadata) or the user's report.

## Running

```bash
python fixtures/declared-incompatible/build.py
cargo run --manifest-path rust/Cargo.toml --bin fixture_runner -- fixtures/declared-incompatible
```
