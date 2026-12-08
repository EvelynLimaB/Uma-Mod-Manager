# Fixture: externally-changed

The refusal side of the undo rule.

## What is asserted

| assertion | value |
|---|---|
| the restore | **fails** with `changed outside the manager` |
| `dd/recover` after the run | unchanged (`new-vanilla-after-patch`) |

The manager installed one digest; the file on disk is another. Undoing would
overwrite bytes the manager does not own — the game's newer vanilla, another
tool's edit, or a mod installed elsewhere. So it refuses, and the assertion that
the file is untouched matters as much as the error.

## Running

```bash
python fixtures/externally-changed/build.py
cargo run --manifest-path rust/Cargo.toml --bin fixture_runner -- fixtures/externally-changed
```
