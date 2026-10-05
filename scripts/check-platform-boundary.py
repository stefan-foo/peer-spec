#!/usr/bin/env python3
"""Fail when OS-specific constructs appear in the core outside its platform module (ADR-006).

`crates/peer-spec-core/src/platform/` is the only place allowed to use `libc`, `std::os::*`,
`cfg(target_os ...)`, `cfg!(target_os ...)`, `cfg(unix)` or `cfg(windows)`. Test files may use
them only where an entry in ALLOWLIST below names the file, the exact line and why it builds a
platform fixture. Stale allowlist entries also fail, so the list cannot outgrow its uses.

Usage: python3 scripts/check-platform-boundary.py   (Python 3.11+, standard library only)
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parent.parent
SOURCE = REPOSITORY / "crates" / "peer-spec-core" / "src"
PLATFORM = SOURCE / "platform"

FORBIDDEN = re.compile(
    r"\blibc::"
    r"|\buse\s+libc\b"
    r"|\bextern\s+crate\s+libc\b"
    r"|\bstd::os::"
    r"|\bcfg(?:_attr)?!?\([^\n]*?\b(?:target_os|target_family|unix|windows)\b"
    r"|\btarget_family\b"
)

FIXTURE_PERMISSIONS = "use std::os::unix::fs::PermissionsExt;"
FIXTURE_REASON = "sets Unix permission bits on disposable provider scripts and fixture files"

# (path relative to crates/peer-spec-core/src, exact stripped line) -> reason. Test files only.
ALLOWLIST: dict[tuple[str, str], str] = {
    ("agent/continuity_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("agent/provider_cache_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("agent/refinement/provider/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("agent/review_comments/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("agent/scheduling/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("agent/session_protocol_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("agent/stop_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("storage/data_directory_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("storage_maintenance/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
}


def is_test_file(relative: str) -> bool:
    name = relative.rsplit("/", 1)[-1]
    return (
        name.endswith("_tests.rs")
        or name == "tests.rs"
        or relative.startswith("tests/")
        or "/tests/" in relative
    )


def main() -> int:
    if not SOURCE.is_dir():
        print(f"error: {SOURCE} not found", file=sys.stderr)
        return 2
    for key in ALLOWLIST:
        if not is_test_file(key[0]):
            print(f"error: allowlist entry {key[0]} is not a test file", file=sys.stderr)
            return 2
    violations: list[str] = []
    used: set[tuple[str, str]] = set()
    for path in sorted(SOURCE.rglob("*.rs")):
        if PLATFORM in path.parents:
            continue
        relative = path.relative_to(SOURCE).as_posix()
        text = path.read_text(encoding="utf-8")
        for number, line in enumerate(text.splitlines(), start=1):
            if not FORBIDDEN.search(line):
                continue
            key = (relative, line.strip())
            if key in ALLOWLIST:
                used.add(key)
                continue
            violations.append(f"{relative}:{number}: {line.strip()}")
    stale = sorted(set(ALLOWLIST) - used)
    if violations:
        print(
            "OS-specific code outside crates/peer-spec-core/src/platform/ (ADR-006). "
            "Add or use a platform function instead:",
            file=sys.stderr,
        )
        for violation in violations:
            print(f"  {violation}", file=sys.stderr)
    if stale:
        print("Allowlist entries that no longer match a line; remove them:", file=sys.stderr)
        for relative, line in stale:
            print(f"  {relative}: {line}", file=sys.stderr)
    if violations or stale:
        return 1
    print(f"Platform boundary holds ({len(used)} allowlisted test fixture lines).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
