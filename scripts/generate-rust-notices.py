#!/usr/bin/env python3
"""Consolidate audited Cargo crate notices from an offline source cache."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import tomllib
from pathlib import Path

LICENSE_FILE = re.compile(
    r"^(?:license(?:[-.].*)?|copying(?:[-.].*)?|notice(?:[-.].*)?|"
    r"unlicense(?:[-.].*)?|patents?(?:[-.].*)?)$",
    re.IGNORECASE,
)
PACKAGE_BEGIN = re.compile(r"^===== BEGIN PACKAGE (\S+) (\S+) =====$", re.MULTILINE)
PACKAGE_END = re.compile(r"^===== END PACKAGE (\S+) (\S+) =====$", re.MULTILINE)
LICENSE_BEGIN = re.compile(
    r"^----- BEGIN LICENSE (?P<name>.+) sha256=(?P<digest>[0-9a-f]{64}) -----\n",
    re.MULTILINE,
)
LICENSE_END = re.compile(r"^----- END LICENSE (?P<name>.+) -----$", re.MULTILINE)

# These names are used only when an audited archive omitted its declared
# license files. The complete SPDX text is retained from the previous
# consolidated notice artifact; package README content below supplies the
# archive-specific attribution that a generic SPDX text cannot provide.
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
        raise SystemExit(
            f"expected one cached source archive for {name} {version}; found {found}. "
            "Set CARGO_HOME or --cargo-home to the audited offline Cargo cache."
        )
    return candidates[0]


def package_sections(text: str) -> dict[tuple[str, str], str]:
    sections: dict[tuple[str, str], str] = {}
    matches = list(PACKAGE_BEGIN.finditer(text))
    for index, begin in enumerate(matches):
        end = PACKAGE_END.search(text, begin.end())
        next_begin = matches[index + 1] if index + 1 < len(matches) else None
        if end is None or (next_begin is not None and end.start() > next_begin.start()):
            continue
        sections[(begin.group(1), begin.group(2))] = text[begin.end() : end.start()]
    return sections


def previous_license_blocks(section: str) -> list[tuple[str, str]]:
    blocks: list[tuple[str, str]] = []
    for begin in LICENSE_BEGIN.finditer(section):
        end = next(
            (
                candidate
                for candidate in LICENSE_END.finditer(section, begin.end())
                if candidate.group("name") == begin.group("name")
            ),
            None,
        )
        if end is None:
            continue
        body = section[begin.end() : end.start()]
        if not body.endswith("\n"):
            body += "\n"
        blocks.append((begin.group("name"), body))
    return blocks


def line_value(section: str, label: str) -> str:
    prefix = f"{label}: "
    for line in section.splitlines():
        if line.startswith(prefix):
            return line[len(prefix) :]
    return ""


def single_line(value: object) -> str:
    return " ".join(str(value or "").split())


def authors_value(audited_package: dict) -> str:
    return json.dumps(audited_package.get("authors") or [], ensure_ascii=False, separators=(",", ":"))


def fallback_names(expression: str) -> list[str]:
    names: list[str] = []
    for identifier in SPDX_FILE_NAMES:
        if identifier in expression:
            names.append(SPDX_FILE_NAMES[identifier])
    return names


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument(
        "--cargo-home",
        type=Path,
        default=Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")),
        help="offline Cargo home containing registry/src exact crate archives",
    )
    parser.add_argument("--output", type=Path, default=None)
    parser.add_argument(
        "--previous-notices",
        type=Path,
        default=None,
        help="existing consolidated file used for canonical SPDX text when an archive omits license files",
    )
    args = parser.parse_args()
    root = args.repo_root.resolve()
    cargo_home = args.cargo_home.expanduser().resolve()
    output = (args.output or root / "vendor" / "RUST_NOTICES.txt").resolve()
    previous_path = (args.previous_notices or root / "vendor" / "RUST_NOTICES.txt").resolve()
    lock_path = root / "Cargo.lock"
    metadata_path = root / "vendor" / "build-metadata" / "cargo-metadata.json"
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    audited = json.loads(metadata_path.read_text(encoding="utf-8"))
    audited_by_key = {
        (package["name"], package["version"]): package
        for package in audited["packages"]
        if (package.get("source") or "").startswith("registry+")
    }
    packages = sorted(
        (package for package in lock["package"] if package.get("source", "").startswith("registry+")),
        key=lambda package: (package["name"], package["version"]),
    )
    lock_digest = hashlib.sha256(lock_path.read_bytes()).hexdigest()
    previous_sections: dict[tuple[str, str], str] = {}
    if previous_path.is_file():
        previous_text = previous_path.read_text(encoding="utf-8")
        previous_sections = package_sections(previous_text)
    sections: list[str] = []
    fallback_count = 0
    for package in packages:
        key = (package["name"], package["version"])
        audited_package = audited_by_key.get(key)
        if audited_package is None:
            raise SystemExit(f"missing audited metadata for {package['name']} {package['version']}")
        package_dir = cargo_source_dir(cargo_home, *key)
        manifest = tomllib.loads((package_dir / "Cargo.toml").read_text(encoding="utf-8"))
        manifest_package = manifest.get("package", {})
        if (manifest_package.get("name"), manifest_package.get("version")) != key:
            raise SystemExit(f"cached Cargo archive identity mismatch: {package_dir}")
        files = sorted(
            (path for path in package_dir.iterdir() if path.is_file() and LICENSE_FILE.match(path.name)),
            key=lambda path: path.name.casefold(),
        )
        fallback = not files
        if fallback:
            fallback_count += 1
            previous = previous_sections.get(key, "")
            # A dependency addition changes the lock digest, but unchanged
            # archives retain their audited attribution by exact checksum.
            if line_value(previous, "Crate checksum (SHA-256)") != package.get("checksum"):
                raise SystemExit(f"{package['name']} {package['version']} fallback archive checksum changed")
            blocks = previous_license_blocks(previous)
            expected_names = fallback_names(audited_package.get("license", ""))
            block_names = [name for name, _ in blocks]
            if not blocks or set(block_names) != set(expected_names):
                raise SystemExit(
                    f"{package['name']} {package['version']} archive has no license files and no matching "
                    "canonical SPDX blocks in the previous consolidated notice; retain the current "
                    "vendor/RUST_NOTICES.txt before regenerating."
                )
        else:
            blocks = [(path.name, normalize_text(path.read_bytes())) for path in files]
        readme_name = manifest_package.get("readme")
        readme_path = package_dir / readme_name if isinstance(readme_name, str) else package_dir / "README.md"
        if fallback and not readme_path.is_file():
            alternatives = sorted(package_dir.glob("README*"))
            readme_path = alternatives[0] if alternatives else readme_path
        readme = normalize_text(readme_path.read_bytes()) if fallback and readme_path.is_file() else None
        if fallback and readme is None:
            raise SystemExit(f"{package['name']} {package['version']} archive has no README for attribution: {package_dir}")
        lines = [
            f"===== BEGIN PACKAGE {package['name']} {package['version']} =====",
            f"License expression: {audited_package.get('license', '')}",
            f"Source: {package['source']}",
            f"Source URL: https://crates.io/crates/{package['name']}/{package['version']}",
            f"Repository: {audited_package.get('repository') or ''}",
            f"Documentation: {audited_package.get('documentation') or ''}",
            f"Description: {single_line(audited_package.get('description'))}",
            f"Authors: {authors_value(audited_package)}",
            f"Crate checksum (SHA-256): {package.get('checksum', '')}",
            f"License provenance: {'canonical SPDX text; crate archive omitted license/notice files' if fallback else 'crate archive license/notice files'}",
            f"License files: {', '.join(name for name, _ in blocks)}",
        ]
        if readme is not None:
            lines.extend([f"Package README file: {readme_path.name}", ""])
        else:
            lines.append("")
        for name, body in blocks:
            digest = hashlib.sha256(body.encode("utf-8")).hexdigest()
            lines.append(f"----- BEGIN LICENSE {name} sha256={digest} -----")
            lines.extend(body.rstrip("\n").split("\n"))
            lines.append(f"----- END LICENSE {name} -----")
            lines.append("")
        if readme is not None:
            digest = hashlib.sha256(readme.encode("utf-8")).hexdigest()
            lines.append(f"----- BEGIN PACKAGE README {readme_path.name} sha256={digest} -----")
            lines.extend(readme.rstrip("\n").split("\n"))
            lines.append(f"----- END PACKAGE README {readme_path.name} -----")
            lines.append("")
        lines.append(f"===== END PACKAGE {package['name']} {package['version']} =====")
        sections.append("\n".join(lines))
    header = [
        "# Peer Spec Rust registry license notices",
        "# Generated from Cargo.lock, audited metadata, and the offline Cargo source cache.",
        "# Exact archive license/notice files are consolidated here; fallback sections retain canonical SPDX text plus the archive README.",
        f"# Application lock SHA-256: {lock_digest}",
        "",
    ]
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(header + sections) + "\n", encoding="utf-8")
    print(f"Generated {output} from {len(packages)} registry packages ({fallback_count} canonical fallback packages).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
