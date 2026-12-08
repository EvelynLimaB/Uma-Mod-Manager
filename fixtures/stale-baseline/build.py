"""Materialise the stale-baseline fixture.

Scenario: a mod was installed under metadata v1, then the game updated. The live
asset is the new vanilla, and the stored baseline is from v1. Restoring it would
silently downgrade the asset, so the manager must refuse.

    python fixtures/stale-baseline/build.py
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent

BEFORE = "before-apply"
NEW_VANILLA = "new-vanilla-after-patch"
OLD_META = "meta-v1"
NEW_META = "meta-v2-after-patch"


def put(relative: str, payload: str) -> None:
    path = ROOT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload.encode("utf-8"))


def sha(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


put("input/game/Persistent/dat/dd/recover", NEW_VANILLA)
put("input/manager/baseline/dd/recover", BEFORE)

put(
    "input/manager/baseline/dd/recover.umml-sha256",
    json.dumps(
        {
            "version": 1,
            "sha256": sha(BEFORE),
            "captured_at": "2026-01-01T00:00:00+00:00",
            "target_id": "{{TARGET_ID}}",
            "metadata_fingerprint": sha(OLD_META),
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    "input/manager/baseline/.umml-target.json",
    json.dumps(
        {
            "version": 1,
            "target_id": "{{TARGET_ID}}",
            "dat_path": "{{DAT}}",
            "created_at": "2026-01-01T00:00:00+00:00",
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

# The installed game now ships different metadata.
put("meta", NEW_META)

put(
    "command.json",
    json.dumps(
        {"operation": "restore_baseline", "relative": "dd/recover"},
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put("expect/error.json", json.dumps({"contains": "different game version"}, indent=2) + "\n")
put("expect/tree.json", json.dumps({"dd/recover": sha(NEW_VANILLA)}, indent=2, sort_keys=True) + "\n")
put("expect/state.json", "{}\n")

print(f"fixture written under {ROOT}")
