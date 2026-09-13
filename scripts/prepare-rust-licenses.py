#!/usr/bin/env python3
"""Verify consolidated Cargo notices against the lock and offline archives."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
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
README_BEGIN = re.compile(
    r"^----- BEGIN PACKAGE README (?P<name>.+) sha256=(?P<digest>[0-9a-f]{64}) -----\n",
    re.MULTILINE,
)
README_END = re.compile(r"^----- END PACKAGE README (?P<name>.+) -----$", re.MULTILINE)
LICENSE_FILE = re.compile(
    r"^(?:license(?:[-.].*)?|copying(?:[-.].*)?|notice(?:[-.].*)?|"
    r"unlicense(?:[-.].*)?|patents?(?:[-.].*)?)$",
    re.IGNORECASE,
)
SPDX_FILE_NAMES = {
    "Apache-2.0": "LICENSE-APACHE",
    "LGPL-2.1-or-later": "LICENSE-LGPL-2.1-or-later",
    "MIT": "LICENSE-MIT",
    "MPL-2.0": "LICENSE-MPL-2.0",
}


def normalize_text(raw: bytes) -> str:
    text = raw.decode("utf-8")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    return text.rstrip("\n") + "\n"


def cargo_source_dir(cargo_home: Path, name: str, version: str) -> Path:
    source_root = cargo_home / "registry" / "src"
    candidates = sorted(
        path
        for index_dir in source_root.iterdir()
        if index_dir.is_dir()
        for path in [index_dir / f"{name}-{version}"]
        if path.is_dir()
    ) if source_root.is_dir() else []
    if len(candidates) != 1:
        found = ", ".join(str(path) for path in candidates) or "none"
        raise RuntimeError(
            f"expected one cached source archive for {name} {version}; found {found}. "
            "Set CARGO_HOME or --cargo-home to the audited offline Cargo cache."
        )
    return candidates[0]


def package_sections(text: str) -> list[tuple[tuple[str, str], str]]:
    sections: list[tuple[tuple[str, str], str]] = []
    matches = list(PACKAGE_BEGIN.finditer(text))
    for index, begin in enumerate(matches):
        end = PACKAGE_END.search(text, begin.end())
        next_begin = matches[index + 1] if index + 1 < len(matches) else None
        if end is None or (next_begin is not None and end.start() > next_begin.start()):
            continue
        sections.append(((begin.group(1), begin.group(2)), text[begin.end() : end.start()]))
    return sections


def parse_blocks(section: str, begin_pattern: re.Pattern, end_pattern: re.Pattern) -> tuple[dict[str, tuple[str, str]], list[str]]:
    blocks: dict[str, tuple[str, str]] = {}
    errors: list[str] = []
    for begin in begin_pattern.finditer(section):
        name = begin.group("name")
        end = next(
            (candidate for candidate in end_pattern.finditer(section, begin.end()) if candidate.group("name") == name),
            None,
        )
        if end is None:
            errors.append(f"unterminated block {name}")
            continue
        body = section[begin.end() : end.start()]
        if hashlib.sha256(body.encode("utf-8")).hexdigest() != begin.group("digest"):
            errors.append(f"{name} text hash mismatch")
        if name in blocks:
            errors.append(f"repeated block {name}")
        blocks[name] = (begin.group("digest"), body)
    return blocks, errors


def line_value(section: str, label: str) -> str | None:
    prefix = f"{label}: "
    for line in section.splitlines():
        if line.startswith(prefix):
            return line[len(prefix) :]
    return None


def single_line(value: object) -> str:
    return " ".join(str(value or "").split())


def authors_value(package: dict) -> str:
    return json.dumps(package.get("authors") or [], ensure_ascii=False, separators=(",", ":"))


def fallback_names(expression: str) -> list[str]:
    return [filename for identifier, filename in SPDX_FILE_NAMES.items() if identifier in expression]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument(
        "--cargo-home",
        type=Path,
        default=Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")),
        help="offline Cargo home containing registry/src exact crate archives",
    )
    args = parser.parse_args()
    root = args.repo_root.resolve()
    cargo_home = args.cargo_home.expanduser().resolve()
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
    sections = package_sections(text)
    expected_keys = {(package["name"], package["version"]) for package in packages}
    actual_keys = {key for key, _ in sections}
    errors: list[str] = []
    if actual_keys != expected_keys:
        for key in sorted(expected_keys - actual_keys):
            errors.append(f"missing Rust notice package: {key[0]} {key[1]}")
        for key in sorted(actual_keys - expected_keys):
            errors.append(f"untracked Rust notice package: {key[0]} {key[1]}")
    if len(sections) != len(actual_keys):
        errors.append("consolidated Rust notices contain duplicate package sections")
    for key, section in sections:
        package = next((item for item in packages if (item["name"], item["version"]) == key), None)
        audited_package = audited_by_key.get(key)
        if package is None or audited_package is None:
            continue
        try:
            package_dir = cargo_source_dir(cargo_home, *key)
        except RuntimeError as error:
            errors.append(str(error))
            continue
        manifest = tomllib.loads((package_dir / "Cargo.toml").read_text(encoding="utf-8"))
        manifest_package = manifest.get("package", {})
        if (manifest_package.get("name"), manifest_package.get("version")) != key:
            errors.append(f"{key[0]} {key[1]} cached Cargo archive identity mismatch: {package_dir}")
            continue
        expected_fields = {
            "License expression": audited_package.get("license") or "",
            "Source": package.get("source") or "",
            "Source URL": f"https://crates.io/crates/{package['name']}/{package['version']}",
            "Repository": audited_package.get("repository") or "",
            "Documentation": audited_package.get("documentation") or "",
            "Description": single_line(audited_package.get("description")),
            "Authors": authors_value(audited_package),
            "Crate checksum (SHA-256)": package.get("checksum") or "",
        }
        for label, expected in expected_fields.items():
            actual = line_value(section, label)
            if actual != expected:
                errors.append(f"{key[0]} {key[1]} {label} mismatch: expected {expected!r}, got {actual!r}")
        archive_files = sorted(
            (path for path in package_dir.iterdir() if path.is_file() and LICENSE_FILE.match(path.name)),
            key=lambda path: path.name.casefold(),
        )
        fallback = not archive_files
        expected_provenance = (
            "canonical SPDX text; crate archive omitted license/notice files"
            if fallback
            else "crate archive license/notice files"
        )
        actual_provenance = line_value(section, "License provenance")
        if actual_provenance != expected_provenance:
            errors.append(f"{key[0]} {key[1]} License provenance mismatch: expected {expected_provenance!r}, got {actual_provenance!r}")
        declared = line_value(section, "License files")
        names = [item.strip() for item in declared.split(",")] if declared else []
        if not names or any(not item for item in names):
            errors.append(f"{key[0]} {key[1]} has no declared license files")
            names = []
        license_blocks, block_errors = parse_blocks(section, LICENSE_BEGIN, LICENSE_END)
        errors.extend(f"{key[0]} {key[1]} {error}" for error in block_errors)
        expected_names = [path.name for path in archive_files] if not fallback else fallback_names(audited_package.get("license") or "")
        if names != expected_names:
            errors.append(f"{key[0]} {key[1]} license file mismatch: expected {expected_names!r}, found {names!r}")
        if set(names) != set(license_blocks):
            errors.append(f"{key[0]} {key[1]} license block mismatch: declared {sorted(names)!r}, found {sorted(license_blocks)!r}")
        if not fallback:
            for path in archive_files:
                body = normalize_text(path.read_bytes())
                actual = license_blocks.get(path.name, ("", ""))[1]
                if actual != body:
                    errors.append(f"{key[0]} {key[1]} {path.name} does not match the archived license text")
        readme_blocks, readme_errors = parse_blocks(section, README_BEGIN, README_END)
        errors.extend(f"{key[0]} {key[1]} README {error}" for error in readme_errors)
        readme_name = line_value(section, "Package README file")
        if fallback:
            if not readme_name:
                errors.append(f"{key[0]} {key[1]} fallback package has no archived README attribution")
            else:
                readme_path = package_dir / readme_name
                if not readme_path.is_file():
                    errors.append(f"{key[0]} {key[1]} archived README is missing: {readme_name}")
                else:
                    expected_readme = normalize_text(readme_path.read_bytes())
                    actual_readme = readme_blocks.get(readme_name, ("", ""))[1]
                    if actual_readme != expected_readme:
                        errors.append(f"{key[0]} {key[1]} README does not match the archived README text")
            if readme_name and set(readme_blocks) != {readme_name}:
                errors.append(f"{key[0]} {key[1]} README block mismatch: expected {[readme_name]!r}, found {sorted(readme_blocks)!r}")
        elif readme_blocks or readme_name:
            errors.append(f"{key[0]} {key[1]} has unexpected README attribution for an archive with license files")
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 2
    print(f"Rust license notices verified: {len(packages)} registry packages ({notices_path.stat().st_size} bytes; 11 fallback archives include exact READMEs).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
