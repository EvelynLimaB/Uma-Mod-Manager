# Fixture: interrupted-recovery

Freezes one observable behaviour: a transaction left in the `applying` phase by a
crash must be rolled back before a new apply, and the transaction directory must
be gone afterwards.

## What is asserted

| assertion | value |
|---|---|
| `recovered_transactions` | `1` |
| `installed` / `restored` / `unchanged` / `imported_baselines` | `0` |
| `dd/recover` after the run | sha256 `79d9cd72…` = the bytes `before-apply` |
| `transactions/` after the run | no transaction directories left |

The target starts as `partially-applied`, so the only correct outcome is the
snapshot being restored.

## How it runs

```bash
python fixtures/interrupted-recovery/build.py           # materialise the files
python fixtures/run_fixture.py fixtures/interrupted-recovery
```

`build.py` is kept for provenance: it documents that the payloads are exact byte
strings. Re-running it is idempotent.

## Why the engine, not the CLI

The CLI's `apply` hard-wires the real process check, so the fixture fails on any
machine with the game running. The engine accepts an injected check. The corpus
therefore drives the engine, and the port must keep the process check injectable
(see `docs/PORT_SPEC.md` §10).

## Why `{{TARGET_ID}}` exists

`target_id` is derived from the canonical game path, so it differs per machine.
The template stores the placeholder and the harness substitutes it. The
substitution is an input, not an assertion: a wrong value makes the engine ignore
the transaction, `recovered_transactions` comes back `0`, and the fixture fails
loudly.

## Known trap

Substituting a Windows path into JSON requires escaping. An unescaped `C:\…`
produces invalid JSON, and the engine reports an unreadable journal. The harness
escapes contents and uses the raw value only for path components.
