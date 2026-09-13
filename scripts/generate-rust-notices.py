#!/usr/bin/env python3
"""Consolidate audited crate license files into one deterministic notice file."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import tomllib
from pathlib import Path

LICENSE_FILE = re.compile(
    r"^(?:license(?:[-.].*)?|copying(?:[-.].*)?|notice(?:[-.].*)?|"
    r"unlicense(?:[-.].*)?|patents?(?:[-.].*)?)$",
    re.IGNORECASE,
)


def parse_metadata(path: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            values[key] = value
    return values


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--source-root", type=Path, default=None)
    parser.add_argument("--output", type=Path, default=None)
    args = parser.parse_args()
    root = args.repo_root.resolve()
    source_root = (args.source_root or root / "vendor" / "rust-licenses").resolve()
    output = (args.output or root / "vendor" / "RUST_NOTICES.txt").resolve()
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
    sections: list[str] = []
    for package in packages:
        key = (package["name"], package["version"])
        metadata_file = source_root / f"{package['name']}-{package['version']}" / "METADATA.txt"
        package_dir = metadata_file.parent
        if not metadata_file.is_file():
            raise SystemExit(f"missing package metadata: {metadata_file}")
        values = parse_metadata(metadata_file)
        audited_package = audited_by_key.get(key)
        if audited_package is None:
            raise SystemExit(f"missing audited metadata for {package['name']} {package['version']}")
        for field, expected in {
            "name": package["name"],
            "version": package["version"],
            "license": audited_package.get("license", ""),
            "source": package["source"],
            "checksum": package.get("checksum", ""),
        }.items():
            if values.get(field) != expected:
                raise SystemExit(f"{metadata_file}: {field} does not match the locked audit")
        files = sorted(
            (path for path in package_dir.iterdir() if path.is_file() and LICENSE_FILE.match(path.name)),
            key=lambda path: path.name.casefold(),
        )
        if not files:
            raise SystemExit(f"no license or notice files in {package_dir}")
        lines = [
            f"===== BEGIN PACKAGE {package['name']} {package['version']} =====",
            f"License expression: {audited_package.get('license', '')}",
            f"Source: {package['source']}",
            f"Source URL: {values.get('source_url', '')}",
            f"Repository: {audited_package.get('repository') or ''}",
            f"Documentation: {audited_package.get('documentation') or ''}",
            f"Crate checksum (SHA-256): {package.get('checksum', '')}",
            f"License files: {', '.join(path.name for path in files)}",
            "",
        ]
        for path in files:
            text = path.read_bytes().decode("utf-8").replace("\r\n", "\n").replace("\r", "\n")
            text = text.rstrip("\n") + "\n"
            digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
            lines.append(f"----- BEGIN LICENSE {path.name} sha256={digest} -----")
            lines.extend(text.rstrip("\n").split("\n"))
            lines.append(f"----- END LICENSE {path.name} -----")
            lines.append("")
        lines.append(f"===== END PACKAGE {package['name']} {package['version']} =====")
        sections.append("\n".join(lines))
    header = [
        "# Peer Spec Rust registry license notices",
        "# Generated from Cargo.lock and vendor/build-metadata/cargo-metadata.json.",
        "# This file consolidates exact license/notice files from the audited crate archives.",
        f"# Application lock SHA-256: {hashlib.sha256(lock_path.read_bytes()).hexdigest()}",
        "",
    ]
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(header + sections) + "\n", encoding="utf-8")
    print(f"Generated {output} from {len(packages)} registry packages.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
