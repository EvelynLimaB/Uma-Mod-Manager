# Fixture: option-groups-blocked

The refusal that keeps a variant selection from becoming silent substitution.

## What is asserted

| assertion | value |
|---|---|
| the apply | **fails** with `cannot resolve` |
| the game tree | untouched (`expect/tree.json` is empty) |

## The rule

A profile that asks for a variant this build cannot resolve is refused. Applying
the package default instead would look successful and deploy the wrong bytes —
the failure mode the whole project exists to avoid.

No selection is still allowed: `files` already represents the default set, so a
profile without options deploys normally.

## Removing this fixture

When option-group resolution is implemented, this fixture should be replaced by
one that asserts the selected variant's bytes are the ones installed.
