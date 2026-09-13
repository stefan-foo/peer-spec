#!/usr/bin/env python3
"""Verify the consolidated registry license notices match the application lock."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import tomllib
from pathlib import Path

PACKAGE_BEGIN = re.compile(r"^===== BEGIN PACKAGE (\S+) (\S+) =====$", re.MULTILINE)
PACKAGE_END = re.compile(r"^===== END PACKAGE (\S+) (\S+) =====$", re.MULTILINE)
LICENSE_BEGIN = re.compile(
    r"^----- BEGIN LICENSE (?P<name>.+) sha256=(?P<digest>[0-9a-f]{64}) -----\n",
    re.MULTILINE,
)
LICENSE_END = re.compile(r"^----- END LICENSE (?P<name>.+) -----$", re.MULTILINE)


def line_value(section: str, label: str) -> str | None:
    prefix = f"{label}: "
    for line in section.splitlines():
        if line.startswith(prefix):
            return line[len(prefix) :]
    return None


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    root = args.repo_root.resolve()
    lock_path = root / "Cargo.lock"
    metadata_path = root / "vendor" / "build-metadata" / "cargo-metadata.json"
    notices_path = root / "vendor" / "RUST_NOTICES.txt"
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    audited = json.loads(metadata_path.read_text(encoding="utf-8"))
    audited_by_key = {
        (package["name"], package["version"]): package
        for package in audited["packages"]
        if (package.get("source") or "").startswith("registry+")
    }
    packages = sorted(
        (package for package in lock["package"] if (package.get("source") or "").startswith("registry+")),
        key=lambda package: (package["name"], package["version"]),
    )
    if not notices_path.is_file() or notices_path.is_symlink():
        print(f"missing consolidated Rust notices: {notices_path.relative_to(root)}", file=sys.stderr)
        return 2
    text = notices_path.read_text(encoding="utf-8")
    lock_digest = hashlib.sha256(lock_path.read_bytes()).hexdigest()
    if f"# Application lock SHA-256: {lock_digest}" not in text:
        print("consolidated Rust notices do not identify the current Cargo.lock", file=sys.stderr)
        return 2
    matches = list(PACKAGE_BEGIN.finditer(text))
    expected_keys = {(package["name"], package["version"]) for package in packages}
    actual_keys = {(match.group(1), match.group(2)) for match in matches}
    errors: list[str] = []
    if actual_keys != expected_keys:
        for key in sorted(expected_keys - actual_keys):
            errors.append(f"missing Rust notice package: {key[0]} {key[1]}")
        for key in sorted(actual_keys - expected_keys):
            errors.append(f"untracked Rust notice package: {key[0]} {key[1]}")
    if len(matches) != len(actual_keys):
        errors.append("consolidated Rust notices contain duplicate package sections")
    for index, begin in enumerate(matches):
        key = (begin.group(1), begin.group(2))
        end = PACKAGE_END.search(text, begin.end())
        next_begin = matches[index + 1] if index + 1 < len(matches) else None
        if end is None or (next_begin is not None and end.start() > next_begin.start()):
            errors.append(f"unterminated Rust notice package: {key[0]} {key[1]}")
            continue
        section = text[begin.end() : end.start()]
        package = next((item for item in packages if (item["name"], item["version"]) == key), None)
        audited_package = audited_by_key.get(key)
        if package is None or audited_package is None:
            continue
        expected_fields = {
            "License expression": audited_package.get("license") or "",
            "Source": package.get("source") or "",
            "Source URL": f"https://crates.io/crates/{package['name']}/{package['version']}",
            "Repository": audited_package.get("repository") or "",
            "Documentation": audited_package.get("documentation") or "",
            "Crate checksum (SHA-256)": package.get("checksum") or "",
        }
        for label, expected in expected_fields.items():
            actual = line_value(section, label)
            if actual != expected:
                errors.append(f"{key[0]} {key[1]} {label} mismatch: expected {expected!r}, got {actual!r}")
        declared = line_value(section, "License files")
        names = [item.strip() for item in declared.split(",")] if declared else []
        if not names or any(not item for item in names):
            errors.append(f"{key[0]} {key[1]} has no declared license files")
            names = []
        blocks: dict[str, tuple[str, str]] = {}
        for license_begin in LICENSE_BEGIN.finditer(section):
            name = license_begin.group("name")
            license_end = next(
                (candidate for candidate in LICENSE_END.finditer(section, license_begin.end()) if candidate.group("name") == name),
                None,
            )
            if license_end is None:
                errors.append(f"{key[0]} {key[1]} has an unterminated {name} license block")
                continue
            body = section[license_begin.end() : license_end.start()]
            actual_digest = hashlib.sha256(body.encode("utf-8")).hexdigest()
            if actual_digest != license_begin.group("digest"):
                errors.append(f"{key[0]} {key[1]} {name} text hash mismatch")
            if name in blocks:
                errors.append(f"{key[0]} {key[1]} repeats license block {name}")
            blocks[name] = (license_begin.group("digest"), body)
        if set(names) != set(blocks):
            errors.append(
                f"{key[0]} {key[1]} license file mismatch: declared {sorted(names)!r}, found {sorted(blocks)!r}"
            )
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 2
    print(f"Rust license notices verified: {len(packages)} registry packages ({notices_path.stat().st_size} bytes).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
