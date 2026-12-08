"""Run a behaviour fixture against the reference implementation.

The fixture is a directory containing:

    input/              template tree (manager root and game tree)
    command.json        operation, profile name, and the process-check policy
    expect/result.json  fields of the returned result object
    expect/tree.json    relative path -> sha256, asserted after the run
    expect/state.json   structural assertions (currently: transactions_empty)

Placeholders substituted before the run: {{DAT}}, {{TARGET_ID}}.

Why this drives the engine instead of the CLI: the CLI's `apply` hard-wires the
real process check, so every fixture would fail on a machine with the game open.
The engine accepts an injected check, which is what makes the corpus
deterministic. The process check is therefore part of the port contract: it must
stay injectable.

The harness computes {{TARGET_ID}} itself. That is an *input* to the fixture, not
an assertion about it: if the computed id differs from the implementation's, the
transaction is ignored, recovery does not happen, and `recovered_transactions`
comes back 0 — a loud failure.

    python fixtures/run_fixture.py fixtures/interrupted-recovery
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT))

from umml_manager.engine import ApplyEngine  # noqa: E402
from umml_manager.models import Profile  # noqa: E402
from umml_manager.resolver import resolve_profile  # noqa: E402
from umml_manager.store import ManagerStore  # noqa: E402


def target_id(dat_path: Path) -> str:
    """Same contract as the manager: sha256 of the canonical path, first 20 hex chars."""
    try:
        canonical = str(dat_path.resolve())
    except OSError:
        canonical = str(dat_path.absolute())
    return hashlib.sha256(canonical.encode("utf-8", errors="surrogateescape")).hexdigest()[:20]


def copy_template(source: Path, destination: Path, values: dict[str, str]) -> None:
    # Placeholders appear both in path components and inside JSON string literals.
    # A Windows path contains backslashes, which are invalid JSON escapes when
    # inserted raw, so file contents need the JSON-escaped form.
    escaped = {key: json.dumps(value)[1:-1] for key, value in values.items()}
    for item in source.rglob("*"):
        relative = item.relative_to(source).as_posix()
        for key, value in values.items():
            relative = relative.replace(key, value)
        target = destination / Path(relative)
        if item.is_dir():
            target.mkdir(parents=True, exist_ok=True)
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        data = item.read_bytes()
        for key, value in escaped.items():
            data = data.replace(key.encode(), value.encode())
        target.write_bytes(data)


def file_sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_fixture(fixture: Path) -> list[str]:
    command = json.loads((fixture / "command.json").read_text(encoding="utf-8"))
    expected_result = json.loads((fixture / "expect" / "result.json").read_text(encoding="utf-8"))
    expected_tree = json.loads((fixture / "expect" / "tree.json").read_text(encoding="utf-8"))
    expected_state = json.loads((fixture / "expect" / "state.json").read_text(encoding="utf-8"))

    work = Path(tempfile.mkdtemp(prefix="umml-fixture-"))
    try:
        game = work / "game"
        manager = work / "manager"
        dat = game / "Persistent" / "dat"
        dat.mkdir(parents=True)
        manager.mkdir(parents=True)

        values = {
            "{{DAT}}": str(dat.resolve()),
            "{{TARGET_ID}}": target_id(dat),
        }
        copy_template(fixture / "input" / "game", game, values)
        copy_template(fixture / "input" / "manager", manager, values)

        store = ManagerStore(manager)
        engine = ApplyEngine(
            store,
            dat,
            process_check=lambda *_args, **_kwargs: (),
        )
        resolution = resolve_profile(
            Profile(command["profile"], []),
            [],
            target_region="",
            target_installation_key="",
            metadata_fingerprint="",
        )
        result = engine.apply(resolution)

        failures: list[str] = []
        for field, expected in expected_result["result"].items():
            actual = getattr(result, field, "<missing>")
            if actual != expected:
                failures.append(f"{field}: expected {expected!r}, got {actual!r}")

        for relative, digest in expected_tree.items():
            path = dat / relative
            if not path.is_file():
                failures.append(f"missing target file: {relative}")
            elif file_sha(path) != digest:
                failures.append(f"hash mismatch for {relative}")

        if expected_state.get("transactions_empty"):
            transactions = manager / "transactions"
            leftovers = (
                sorted(item.name for item in transactions.iterdir() if item.is_dir())
                if transactions.is_dir()
                else []
            )
            if leftovers:
                failures.append(f"transactions not cleaned: {leftovers}")

        return failures
    finally:
        if os.environ.get("UMML_KEEP_FIXTURE"):
            print(f"kept fixture tree: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: run_fixture.py <fixture-dir>")
        return 2
    fixture = Path(argv[1]).resolve()
    try:
        failures = run_fixture(fixture)
    except Exception as exc:  # noqa: BLE001 - the fixture failing loudly is the point
        print(f"ERROR {fixture.name}: {type(exc).__name__}: {exc}")
        return 1
    if failures:
        print(f"FAIL {fixture.name}")
        for failure in failures:
            print(f"  - {failure}")
        return 1
    print(f"PASS {fixture.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
