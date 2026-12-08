"""Materialise the externally-changed fixture.

Same shape as stale-baseline, except the file on disk is not the one the manager
installed. Undoing here would overwrite somebody else's bytes — the game's new
vanilla, another tool's edit, or a mod installed by something other than us — so
the restore must refuse and touch nothing.

    python fixtures/externally-changed/build.py
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent

BEFORE = "before-apply"
INSTALLED_BY_US = "bytes-we-installed"
CHANGED_BY_GAME = "new-vanilla-after-patch"
OLD_META = "meta-v1"
NEW_META = "meta-v2-after-launch"


def put(relative: str, payload: str) -> None:
    path = ROOT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload.encode("utf-8"))


def sha(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


put("input/game/Persistent/dat/dd/recover", CHANGED_BY_GAME)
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

put("meta", NEW_META)

put(
    "command.json",
    json.dumps(
        {
            "operation": "restore_baseline",
            "relative": "dd/recover",
            "expected_installed": sha(INSTALLED_BY_US),
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    "expect/error.json",
    json.dumps({"contains": "changed outside the manager"}, indent=2) + "\n",
)
put(
    "expect/tree.json",
    json.dumps({"dd/recover": sha(CHANGED_BY_GAME)}, indent=2, sort_keys=True) + "\n",
)
put("expect/state.json", "{}\n")

print(f"fixture written under {ROOT}")
