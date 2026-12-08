"""Materialise the orphaned-target fixture.

Scenario: a mod replaced `dd/recover` under an older game version. The current
metadata no longer contains that path, so the manager must be able to say which
mod owns it and that the game changed underneath it.

    python fixtures/orphaned-target/build.py
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
INSTALLED = "bytes-installed-by-the-mod"


def put(relative: str, payload: str) -> None:
    path = ROOT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload.encode("utf-8"))


def sha(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


put("input/game/Persistent/dat/dd/recover", INSTALLED)

put(
    "input/manager/active.json",
    json.dumps(
        {
            "version": 2,
            "updated_at": "2026-01-01T00:00:00+00:00",
            "target_id": "{{TARGET_ID}}",
            "dat_path": "{{DAT}}",
            "transaction_id": "apply-{{TARGET_ID}}-committed",
            "files": {
                "dd/recover": {
                    "owner": "sukumizu-costume",
                    "version": "1.2",
                    "sha256": sha(INSTALLED),
                    "profile": "Global Main",
                }
            },
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

# The current game version knows about other assets, not this one.
put("input/known-targets.json", json.dumps(["some/other/asset"], indent=2) + "\n")

put("command.json", json.dumps({"operation": "diagnose"}, indent=2, sort_keys=True) + "\n")

put(
    "expect/diagnosis.json",
    json.dumps(
        {"dd/recover": {"owner": "sukumizu-costume", "mod_version": "1.2", "target": "orphaned"}},
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put("expect/tree.json", json.dumps({"dd/recover": sha(INSTALLED)}, indent=2, sort_keys=True) + "\n")
put("expect/state.json", "{}\n")

print(f"fixture written under {ROOT}")
