"""Materialise the option-groups-blocked fixture.

A profile selects a variant the engine cannot resolve yet. Deploying the default
selection instead would be silently wrong, so the apply must refuse.
"""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def put(relative: str, payload: str) -> None:
    path = ROOT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload.encode("utf-8"))


put(
    "input/manager/mods.json",
    json.dumps(
        {
            "version": 2,
            "mods": [
                {
                    "id": "m1",
                    "name": "Configurable",
                    "version": "1",
                    "regions": ["global"],
                    "prepared_path": "{{PREPARED}}",
                    "files": {
                        "dd/a": "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511"
                    },
                    "option_groups": {"color": {"kind": "single"}},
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
            "profiles": [
                {
                    "name": "On",
                    "enabled": ["m1"],
                    "region": "global",
                    "options": {"m1": {"color": "red"}},
                }
            ],
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    "command.json",
    json.dumps(
        {"operation": "engine_apply", "profile": "On", "region": "global"},
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put("expect/error.json", json.dumps({"contains": "cannot resolve"}, indent=2) + "\n")
put("expect/tree.json", "{}\n")
put("expect/state.json", "{}\n")

print(f"fixture written under {ROOT}")
