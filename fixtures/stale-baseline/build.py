"""Materialise the undo-after-metadata-drift fixture.

Scenario taken from a real incident: a mod was installed, then the game rewrote
its metadata on launch (which it does without a patch). The installed file is
still ours, so undoing must work — a restore gated on the metadata fingerprint
would leave the user with a broken game and no way back.

    python fixtures/stale-baseline/build.py
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent

BEFORE = "before-apply"
INSTALLED = "bytes-installed-by-the-mod"
OLD_META = "meta-v1"
NEW_META = "meta-v2-after-launch"


def put(relative: str, payload: str) -> None:
    path = ROOT / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload.encode("utf-8"))


def sha(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


# The game still holds the bytes the manager installed.
put("input/game/Persistent/dat/dd/recover", INSTALLED)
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

# The game rewrote its metadata when it started.
put("meta", NEW_META)

put(
    "command.json",
    json.dumps(
        {
            "operation": "restore_baseline",
            "relative": "dd/recover",
            "expected_installed": sha(INSTALLED),
        },
        indent=2,
        sort_keys=True,
    )
    + "\n",
)

put("expect/tree.json", json.dumps({"dd/recover": sha(BEFORE)}, indent=2, sort_keys=True) + "\n")
put("expect/state.json", "{}\n")

stale_error = ROOT / "expect" / "error.json"
if stale_error.exists():
    stale_error.unlink()

print(f"fixture written under {ROOT}")
