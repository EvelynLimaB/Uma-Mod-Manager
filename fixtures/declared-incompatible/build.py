"""Materialise the declared-incompatible fixture.

A package declares which game version it was built against. The installed game is
another version, so the apply must refuse before writing a single byte. This is
the only case the manager can prove without inspecting bundle internals.

    python fixtures/declared-incompatible/build.py
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent

VANILLA = "vanilla"
MOD_BYTES = "bytes-built-for-the-old-game"
OLD_META = "meta-v1"
CURRENT_META = "meta-v2-after-patch"


def put(relative: str, payload: str) -> None:
    path = ROOT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload.encode("utf-8"))


def sha(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


put("input/game/Persistent/dat/dd/recover", VANILLA)
put("input/prepared/m1/dd/recover", MOD_BYTES)

put(
    "input/manager/mods.json",
    json.dumps(
        {
            "version": 2,
            "mods": [
                {
                    "id": "m1",
                    "name": "Built for the previous build",
                    "version": "1",
                    "regions": ["global"],
                    "prepared_path": "{{PREPARED}}",
                    "files": {"dd/recover": sha(MOD_BYTES)},
                    "compatibility": {"metadata_fingerprint": sha(OLD_META)},
                }
            ],
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    "input/manager/profiles.json",
    json.dumps(
        {
            "version": 2,
            "profiles": [{"name": "On", "enabled": ["m1"], "region": "global"}],
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

# The installed game is a newer version than the one the package declares.
put("meta", CURRENT_META)

put(
    "command.json",
    json.dumps(
        {"operation": "engine_apply", "profile": "On", "region": "global"},
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    "expect/error.json",
    json.dumps({"contains": "built for another version"}, indent=2) + "\n",
)
put("expect/tree.json", json.dumps({"dd/recover": sha(VANILLA)}, indent=2, sort_keys=True) + "\n")
put("expect/state.json", "{}\n")

print(f"fixture written under {ROOT}")
