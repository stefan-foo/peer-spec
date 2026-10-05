#!/usr/bin/env python3
"""Fail when OS-specific constructs appear in the core outside its platform module (ADR-006).

`crates/peer-spec-core/src/platform/` is the only place allowed to use `libc`, `std::os::*`,
`cfg(target_os ...)`, `cfg!(target_os ...)`, `cfg(unix)` or `cfg(windows)`. Two exceptions exist:

- A test that exercises behaviour only Unix provides may be gated, on the single line directly
  above its `#[test]`, with exactly `#[cfg_attr(not(unix), ignore = "<reason>")]` or
  `#[cfg(unix)] // <reason>` (the latter only when the test does not compile elsewhere). The
  gates are counted in the summary so they stay visible.
- Test files may use them where an entry in ALLOWLIST below names the file, the exact line and
  why it builds a platform fixture. Stale allowlist entries also fail, so the list cannot outgrow
  its uses.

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

# A Unix-only test gate: ignored elsewhere with a reason, or compiled only on Unix with a reason.
TEST_GATE = re.compile(
    r'^#\[cfg_attr\(not\(unix\), ignore = "[^"]{8,}"\)\]$'
    r'|^#\[cfg\(unix\)\] // \S.{7,}$'
)

# (path relative to crates/peer-spec-core/src, exact stripped line) -> reason. Test files only.
# Platform fixtures now live in `platform::fixtures`, so no entry is needed today.
ALLOWLIST: dict[tuple[str, str], str] = {}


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
    gates = 0
    for path in sorted(SOURCE.rglob("*.rs")):
        if PLATFORM in path.parents:
            continue
        relative = path.relative_to(SOURCE).as_posix()
        text = path.read_text(encoding="utf-8")
        lines = text.splitlines()
        for number, line in enumerate(lines, start=1):
            if not FORBIDDEN.search(line):
                continue
            following = next((later.strip() for later in lines[number:] if later.strip()), "")
            if TEST_GATE.match(line.strip()) and following == "#[test]":
                gates += 1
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
    print(
        f"Platform boundary holds ({len(used)} allowlisted test fixture lines, "
        f"{gates} Unix-only test gates)."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
