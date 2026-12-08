"""Materialise the interrupted-recovery fixture files byte-exactly.

Run once; the generated files are committed alongside this script, which is kept
for provenance: it documents that the payloads are exact byte strings, not text
files that happen to end with a newline.

    python fixtures/interrupted-recovery/build.py
"""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent

BEFORE = "before-apply"
PARTIAL = "partially-applied"
BEFORE_SHA = "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511"

TRANSACTION = "input/manager/transactions/apply-{{TARGET_ID}}-interrupted"


def put(relative: str, payload: str) -> None:
    path = ROOT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload.encode("utf-8"))


put("input/game/Persistent/dat/dd/recover", PARTIAL)
put(f"{TRANSACTION}/snapshots/dd/recover", BEFORE)

put(
    "input/manager/settings.json",
    json.dumps({"dat_path": "{{DAT}}", "version": 1}, indent=2, sort_keys=True) + "\n",
)

put(
    "input/manager/profiles.json",
    json.dumps(
        {
            "profiles": [
                {
                    "enabled": [],
                    "installation_key": "",
                    "name": "Off",
                    "options": {},
                    "region": "",
                }
            ],
            "version": 2,
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    f"{TRANSACTION}/journal.json",
    json.dumps(
        {
            "version": 2,
            "transaction_id": "apply-{{TARGET_ID}}-interrupted",
            "target_id": "{{TARGET_ID}}",
            "dat_path": "{{DAT}}",
            "phase": "applying",
            "manifest": {"dd/recover": {"existed": True, "sha256": BEFORE_SHA}},
            "updated_at": "2026-01-01T00:00:00+00:00",
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    "command.json",
    json.dumps(
        {
            "operation": "engine_apply_empty",
            "profile": "Off",
            "process_check": "injected",
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put(
    "expect/result.json",
    json.dumps(
        {
            "result": {
                "imported_baselines": 0,
                "installed": 0,
                "recovered_transactions": 1,
                "restored": 0,
                "unchanged": 0,
            }
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put("expect/tree.json", json.dumps({"dd/recover": BEFORE_SHA}, indent=2, sort_keys=True) + "\n")

put(
    "expect/state.json",
    json.dumps({"transactions_empty": True}, indent=2, sort_keys=True) + "\n",
)

print(f"fixture written under {ROOT}")
