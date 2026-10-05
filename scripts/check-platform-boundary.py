#!/usr/bin/env python3
"""Fail when OS-specific constructs appear in the core outside its platform module (ADR-006).

`crates/peer-spec-core/src/platform/` is the only place allowed to use `libc`, `windows_sys`,
`nix`, `rustix`, `winapi`, `std::os::*`, `cfg(target_os|target_family|target_vendor|target_env)`,
`cfg(unix)`, `cfg(windows)`, `extern "C"`/`extern "system"` or `#[link]`. Comments and string
literals are ignored. `use` statements, attributes and `cfg!`/`cfg_attr!` calls are joined across
lines before matching, so rustfmt wrapping and grouped imports cannot hide a violation.

`src/` and `tests/` are both scanned. Test files may use these constructs only where an entry in
ALLOWLIST below names the file, the exact line text (a multi-line statement is its whitespace
collapsed text) and why it builds a platform fixture. Stale allowlist entries also fail, so the
list cannot outgrow its uses.

Usage: python3 scripts/check-platform-boundary.py   (Python 3.11+, standard library only)
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

REPOSITORY = Path(__file__).resolve().parent.parent
CORE = REPOSITORY / "crates" / "peer-spec-core"
PLATFORM_PREFIX = "src/platform/"
SCANNED_DIRECTORIES = ("src", "tests")

# Matched against every code line (and every joined statement) with comments and strings removed.
ALWAYS_FORBIDDEN = re.compile(
    r"\blibc::"
    r"|\buse\s+libc\b"
    r"|\bextern\s+crate\s+libc\b"
    r"|\bstd::os\b"
    r"|\bcore::os\b"
    r"|\bos::(?:unix|fd|windows|darwin|linux|raw|wasi)\b"
    r"|\b(?:target_os|target_family|target_vendor|target_env)\b"
    r'|\bextern\s+"(?:C|system)(?:-unwind)?"'
    r"|\bextern\s*\{"
    r"|#!?\s*\[\s*link\b"
    r"|(?<!\w)(?<!\w::)(?:windows_sys|windows|nix|rustix|winapi)::"
)
# Matched only inside attributes and cfg!/cfg_attr! calls, where bare `unix`/`windows` are cfg atoms.
CFG_FORBIDDEN = re.compile(r"\b(?:unix|windows)\b")
# Matched only inside `use std::...`/`use core::...` statements: `use std::{os, ...};`.
STD_USE_FORBIDDEN = re.compile(r"(?<![\w:])os\b")
STD_USE = re.compile(r"^(?:pub(?:\([^)]*\))?\s+)?use\s+(?:std|core)\b")
USE_STATEMENT = re.compile(r"(?<!\w)(?:pub(?:\([^)]*\))?\s+)?use\b[^;]*;")
CFG_CALL = re.compile(r"\bcfg(?:_attr)?!\s*\(")
ATTRIBUTE_START = re.compile(r"#!?\s*\[")
RAW_STRING = re.compile(r'b?r(#*)"')
CHAR_LITERAL = re.compile(r"b?'(?:\\[^']*|[^\\'])'")
EXTERN_BEFORE_ABI = re.compile(r"\bextern\s*$")

FIXTURE_PERMISSIONS = "use std::os::unix::fs::PermissionsExt;"
FIXTURE_REASON = "sets Unix permission bits on disposable provider scripts and fixture files"
UNIX_FIXTURE_REASON = "Unix fixture; ported in T1.8/T1.18"

# (path relative to crates/peer-spec-core, exact line text) -> reason. Test files only.
ALLOWLIST: dict[tuple[str, str], str] = {
    ("src/agent/continuity_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/agent/provider_cache_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/agent/refinement/provider/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/agent/review_comments/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/agent/scheduling/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/agent/session_protocol_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/agent/stop_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/storage/data_directory_tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("src/storage_maintenance/tests.rs", FIXTURE_PERMISSIONS): FIXTURE_REASON,
    ("tests/baseline_store.rs", FIXTURE_PERMISSIONS): UNIX_FIXTURE_REASON,
    (
        "tests/location_completion.rs",
        'std::os::unix::fs::symlink(root.join("outside"), root.join("project/docs/team-link"))',
    ): UNIX_FIXTURE_REASON,
    (
        "tests/project_locator.rs",
        "std::os::unix::fs::symlink(&original_project, &alias).unwrap();",
    ): UNIX_FIXTURE_REASON,
    (
        "tests/references.rs",
        'std::os::unix::fs::symlink(f.root.join("outside.md"), f.root.join("repo/src/linked.md"))',
    ): UNIX_FIXTURE_REASON,
    ("tests/workbench_flows.rs", "std::os::unix::fs::symlink("): UNIX_FIXTURE_REASON,
    (
        "tests/workbench_flows.rs",
        'std::os::unix::fs::symlink(fixture.path("project"), fixture.path("alias")).unwrap();',
    ): UNIX_FIXTURE_REASON,
}


def is_test_file(relative: str) -> bool:
    name = relative.rsplit("/", 1)[-1]
    return (
        name.endswith("_tests.rs")
        or name == "tests.rs"
        or relative.startswith("tests/")
        or "/tests/" in relative
    )


def blank(chunk: str) -> str:
    return "".join(c if c == "\n" else " " for c in chunk)


def strip_comments_and_strings(text: str) -> str:
    """Blank comments and string/char literal contents, keeping length and newlines.

    The ABI string of `extern "C"` is kept because it is what the boundary forbids.
    """
    out: list[str] = []
    i, n = 0, len(text)
    while i < n:
        two = text[i : i + 2]
        previous_is_word = i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_")
        if two == "//":
            end = text.find("\n", i)
            end = n if end == -1 else end
            out.append(blank(text[i:end]))
            i = end
            continue
        if two == "/*":
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            out.append(blank(text[i:j]))
            i = j
            continue
        raw = None if previous_is_word else RAW_STRING.match(text, i)
        if raw:
            closing = '"' + raw.group(1)
            end = text.find(closing, raw.end())
            end = n if end == -1 else end + len(closing)
            out.append(blank(text[i:end]))
            i = end
            continue
        if text[i] == '"' or (text[i] == "b" and not previous_is_word and text[i + 1 : i + 2] == '"'):
            j = text.index('"', i) + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            j = min(j + 1, n)
            literal = text[i:j]
            if EXTERN_BEFORE_ABI.search("".join(out)[-40:]):
                out.append(literal)
            else:
                out.append(blank(literal))
            i = j
            continue
        char = None if previous_is_word else CHAR_LITERAL.match(text, i)
        if char:
            out.append(blank(char.group(0)))
            i = char.end()
            continue
        out.append(text[i])
        i += 1
    return "".join(out)


def balanced_end(text: str, open_index: int) -> int:
    """Index just past the bracket matching the opener at `open_index` (or end of text)."""
    pairs = {"(": ")", "[": "]", "{": "}"}
    stack = [pairs[text[open_index]]]
    j = open_index + 1
    while j < len(text) and stack:
        c = text[j]
        if c in pairs:
            stack.append(pairs[c])
        elif c == stack[-1]:
            stack.pop()
        j += 1
    return j


def statement_spans(cleaned: str) -> list[tuple[int, int, str]]:
    """(start, end, kind) of `use` statements, attributes and cfg!/cfg_attr! calls."""
    spans: list[tuple[int, int, str]] = []
    for match in USE_STATEMENT.finditer(cleaned):
        spans.append((match.start(), match.end(), "use"))
    for match in ATTRIBUTE_START.finditer(cleaned):
        spans.append((match.start(), balanced_end(cleaned, match.end() - 1), "cfg"))
    for match in CFG_CALL.finditer(cleaned):
        spans.append((match.start(), balanced_end(cleaned, match.end() - 1), "cfg"))
    return spans


def collapse(text: str) -> str:
    return " ".join(text.split())


def scan_file(text: str) -> list[tuple[int, str]]:
    """Return (first line number, allowlist key text) for each forbidden construct."""
    cleaned = strip_comments_and_strings(text)
    original_lines = text.splitlines()
    cleaned_lines = cleaned.splitlines()
    findings: set[tuple[int, str]] = set()
    covered: set[int] = set()

    def line_of(index: int) -> int:
        return cleaned.count("\n", 0, index) + 1

    def key_for(first: int, last: int) -> str:
        if first == last:
            return original_lines[first - 1].strip()
        return collapse(" ".join(original_lines[first - 1 : last]))

    for start, end, kind in statement_spans(cleaned):
        unit = collapse(cleaned[start:end])
        flagged = bool(ALWAYS_FORBIDDEN.search(unit))
        if kind == "cfg" and CFG_FORBIDDEN.search(unit):
            flagged = True
        if kind == "use" and STD_USE.match(unit) and STD_USE_FORBIDDEN.search(unit):
            flagged = True
        if flagged:
            first, last = line_of(start), line_of(max(start, end - 1))
            findings.add((first, key_for(first, last)))
            covered.update(range(first, last + 1))
    for number, line in enumerate(cleaned_lines, start=1):
        if number not in covered and ALWAYS_FORBIDDEN.search(line):
            findings.add((number, key_for(number, number)))
    return sorted(findings)


def check(
    core: Path, allowlist: dict[tuple[str, str], str]
) -> tuple[list[str], set[tuple[str, str]]]:
    """Scan `core` (a peer-spec-core-shaped directory); return violations and used allowlist keys."""
    violations: list[str] = []
    used: set[tuple[str, str]] = set()
    for directory in SCANNED_DIRECTORIES:
        root = core / directory
        for path in sorted(root.rglob("*.rs")) if root.is_dir() else []:
            relative = path.relative_to(core).as_posix()
            if relative.startswith(PLATFORM_PREFIX):
                continue
            for number, key_text in scan_file(path.read_text(encoding="utf-8")):
                key = (relative, key_text)
                if is_test_file(relative) and key in allowlist:
                    used.add(key)
                else:
                    violations.append(f"{relative}:{number}: {key_text}")
    return violations, used


def main() -> int:
    if not (CORE / "src").is_dir():
        print(f"error: {CORE / 'src'} not found", file=sys.stderr)
        return 2
    for key in ALLOWLIST:
        if not is_test_file(key[0]):
            print(f"error: allowlist entry {key[0]} is not a test file", file=sys.stderr)
            return 2
    violations, used = check(CORE, ALLOWLIST)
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
