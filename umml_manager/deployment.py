from __future__ import annotations

import json
import os
import subprocess
from pathlib import Path

from . import engine as _engine
from .engine import ApplyError, ApplyResult, LegacyBaselineMigrationRequired
from .resolver import Resolution

_BaseApplyEngine = getattr(
    _engine,
    "_UMML_TRANSACTIONAL_APPLY_ENGINE",
    _engine.ApplyEngine,
)
_engine._UMML_TRANSACTIONAL_APPLY_ENGINE = _BaseApplyEngine  # type: ignore[attr-defined]


class ApplyEngine(_BaseApplyEngine):
    """Public deployment engine with complete resolver and process guards.

    The transactional implementation remains isolated in ``engine.py``. Every
    supported GUI, CLI, package-level, and compatibility entry point resolves to
    this class so callers cannot accidentally ignore planner blocker categories
    or treat failed process inspection as proof that the game is closed.
    """

    def _validate_resolution(self, resolution: Resolution) -> None:
        groups = (
            ("Missing mods", resolution.missing),
            ("Unprepared mods", resolution.unprepared),
            ("Stale prepared caches", resolution.stale_prepared),
            ("Unsupported packages", resolution.unsupported),
            ("Region incompatibilities", resolution.incompatible),
            ("Wrong installation", resolution.wrong_installation),
            ("Invalid manifests", resolution.invalid),
            ("Missing dependencies", resolution.missing_dependencies),
            (
                "Declared incompatibilities",
                resolution.incompatibility_conflicts,
            ),
        )
        problems = [
            f"{label}: {', '.join(values)}"
            for label, values in groups
            if values
        ]
        if problems:
            raise ApplyError(
                "Profile cannot be applied.\n" + "\n".join(problems)
            )

    def _assert_game_closed(self) -> None:
        try:
            running = self.process_check(self.game_dir)
        except Exception as exc:
            raise ApplyError(
                "Could not verify whether Umamusume is running. Game-file writes "
                f"were blocked: {exc}"
            ) from exc
        if running:
            names = ", ".join(
                sorted({getattr(item, "name", "game") for item in running})
            )
            raise ApplyError(
                f"Game is running ({names}); close it before applying changes"
            )

    def apply(self, resolution: Resolution, **options: object):
        """Apply a profile, optionally through the Rust engine.

        Opt-in and development-only: set ``UMML_ENGINE=rust``. The default path
        is unchanged, and the Rust engine re-reads the library, so a profile that
        uses option groups must not be applied this way until the port resolves
        them.
        """
        if os.environ.get("UMML_ENGINE", "").strip().lower() == "rust":
            return _apply_with_rust(self, resolution)
        return super().apply(resolution, **options)  # type: ignore[arg-type]


def _rust_binary(root: Path) -> Path:
    explicit = os.environ.get("UMML_RUST_BIN", "").strip()
    if explicit:
        return Path(explicit).expanduser()
    return root / "umml.exe"


def _apply_with_rust(engine: ApplyEngine, resolution: Resolution) -> ApplyResult:
    engine._validate_resolution(resolution)
    root = Path(engine.store.paths.state).parent
    binary = _rust_binary(root)
    if not binary.is_file():
        raise ApplyError(
            f"UMML_ENGINE=rust, but no Rust binary was found at {binary}. "
            "Set UMML_RUST_BIN to its path."
        )
    meta = Path(engine.dat_path).parent / "meta"
    command = [
        str(binary),
        "apply",
        "--manager",
        str(root),
        "--profile",
        resolution.profile,
        "--dat",
        str(engine.dat_path),
        "--meta",
        str(meta),
        "--json",
    ]
    completed = subprocess.run(
        command,
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout).strip()
        raise ApplyError(
            detail or f"Rust engine exited with code {completed.returncode}"
        )
    lines = [line for line in completed.stdout.splitlines() if line.strip()]
    if not lines:
        raise ApplyError("Rust engine returned no output")
    try:
        payload = json.loads(lines[-1])
    except ValueError as exc:
        raise ApplyError(
            f"Rust engine returned unreadable output: {completed.stdout[:200]}"
        ) from exc
    return ApplyResult(
        installed=int(payload.get("installed", 0)),
        restored=int(payload.get("restored", 0)),
        unchanged=int(payload.get("unchanged", 0)),
        recovered_transactions=int(payload.get("recovered", 0)),
        imported_baselines=int(payload.get("imported_baselines", 0)),
    )


# Compatibility bridge for older internal imports. Package import executes this
# module before ``umml_manager.cli`` or the GUI action modules, so their existing
# ``from .engine import ApplyEngine`` statements receive the validated facade.
# New code should import from ``umml_manager.deployment`` or package root.
_engine.ApplyEngine = ApplyEngine

__all__ = [
    "ApplyEngine",
    "ApplyError",
    "ApplyResult",
    "LegacyBaselineMigrationRequired",
]
