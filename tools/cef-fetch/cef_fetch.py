#!/usr/bin/env python3
"""Prepares the pinned CEF binary distribution for the desktop host (SPEC-008 D29).

`cef-dll-sys` (through `tauri-runtime-cef`) needs a CEF binary distribution at build time. Left
alone, its build script downloads one from the CEF CDN and checks it only against the SHA-1 in the
CDN's own index. This tool instead takes the archive named in `cef-archives.json`, verifies its
size, SHA-1 and SHA-256 against that checked-in record, extracts it in the layout `cef-dll-sys`
expects, and prints `CEF_PATH` for the build. The host's build script
(`crates/peer-spec-desktop/build.rs`) refuses a CEF directory that this tool did not prepare from
the recorded archive.

Subcommands:
  prepare  verify the archive (downloaded, or taken from --archive-dir / PEERSPEC_CEF_ARCHIVE_DIR
           for offline builds), extract it once, print the environment. An existing tree is
           checked as by `verify` instead.
  verify   check an existing prepared tree against the record and its file manifest (each
           file's size and SHA-256, no file added or missing), print the environment.

Exit status 0 on success; 2 on any failure, with the reason on stderr. The environment goes to
stdout. Requires Python 3.11.4+ (tarfile extraction filters). Standard library only.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import sys
import tarfile
import urllib.parse
import urllib.request
from pathlib import Path
from typing import BinaryIO

TOOL_DIR = Path(__file__).resolve().parent
REPO_ROOT = TOOL_DIR.parents[1]
RECORD_PATH = TOOL_DIR / "cef-archives.json"
DEFAULT_OUT = REPO_ROOT / ".build" / "cef"
ARCHIVE_DIR_VARIABLE = "PEERSPEC_CEF_ARCHIVE_DIR"
# Written last into a prepared directory; build.rs compares it with the record.
STAMP_NAME = "peer-spec-cef.json"
# Read by cef-dll-sys (`download_cef::check_archive_json`) to confirm the CEF version.
ARCHIVE_JSON_NAME = "archive.json"
CHUNK = 1 << 20


class Failure(Exception):
    """A refusal reported to the user with exit status 2."""


def load_record(path: Path = RECORD_PATH) -> dict:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise Failure(f"cannot read the CEF record {path}: {error}") from error


def host_target() -> str:
    machine = platform.machine().lower()
    if sys.platform == "win32" and machine in ("amd64", "x86_64"):
        return "x86_64-pc-windows-msvc"
    if sys.platform.startswith("linux") and machine in ("x86_64", "amd64"):
        return "x86_64-unknown-linux-gnu"
    raise Failure(f"no CEF archive is recorded for this host ({sys.platform} {machine}); pass --target")


def archive_entry(record: dict, target: str) -> dict:
    entry = record["archives"].get(target)
    if entry is None:
        recorded = ", ".join(sorted(record["archives"]))
        raise Failure(f"no CEF archive is recorded for {target}; recorded targets: {recorded}")
    return entry


def versioned_location(record: dict, out: Path) -> Path:
    """`<CEF_PATH>/<CEF version>`, the directory cef-dll-sys resolves from its own crate version.

    cef-dll-sys names it after the build metadata of its version (`154.5.0+154.0.34` -> `154.0.34`),
    which is also the leading part of the CEF version.
    """
    short = record["cef_dll_sys_version"].split("+", 1)[1]
    if record["cef_version"].split("+", 1)[0] != short:
        raise Failure(f"the record pairs cef-dll-sys {record['cef_dll_sys_version']} with CEF {record['cef_version']}")
    return out / short


def file_digests(file: BinaryIO) -> tuple[int, str, str]:
    """Size, SHA-1 and SHA-256 of `file` from its current position to its end."""
    size, sha1, sha256 = 0, hashlib.sha1(), hashlib.sha256()
    while chunk := file.read(CHUNK):
        size += len(chunk)
        sha1.update(chunk)
        sha256.update(chunk)
    return size, sha1.hexdigest(), sha256.hexdigest()


def digests(path: Path) -> tuple[int, str, str]:
    with path.open("rb") as file:
        return file_digests(file)


def check_archive_file(file: BinaryIO, name: str, entry: dict) -> None:
    """Checks an open archive against the record and leaves it positioned at the start."""
    size, sha1, sha256 = file_digests(file)
    file.seek(0)
    expected = (entry["size"], entry["sha1"], entry["sha256"])
    if (size, sha1, sha256) != expected:
        raise Failure(
            f"{name} does not match the record: size {size}, sha1 {sha1}, sha256 {sha256}; "
            f"expected size {expected[0]}, sha1 {expected[1]}, sha256 {expected[2]}"
        )


def check_archive(path: Path, entry: dict) -> None:
    size, sha1, sha256 = digests(path)
    expected = (entry["size"], entry["sha1"], entry["sha256"])
    if (size, sha1, sha256) != expected:
        raise Failure(
            f"{path} does not match the record: size {size}, sha1 {sha1}, sha256 {sha256}; "
            f"expected size {expected[0]}, sha1 {expected[1]}, sha256 {expected[2]}"
        )


def download(record: dict, entry: dict, cache: Path) -> Path:
    """Downloads the recorded archive into `cache` unless a verified copy is already there."""
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / entry["name"]
    if archive.is_file():
        try:
            check_archive(archive, entry)
            return archive
        except Failure:
            archive.unlink()
    url = f"{record['download_url']}/{urllib.parse.quote(entry['name'])}"
    if not url.startswith("https://"):
        raise Failure(f"refusing a non-HTTPS CEF download URL: {url}")
    partial = archive.with_name(archive.name + ".partial")
    print(f"downloading {url}", file=sys.stderr)
    try:
        with urllib.request.urlopen(url, timeout=60) as response, partial.open("wb") as file:
            shutil.copyfileobj(response, file, CHUNK)
    except OSError as error:
        partial.unlink(missing_ok=True)
        raise Failure(f"cannot download {url}: {error}") from error
    try:
        check_archive(partial, entry)
    except Failure:
        partial.unlink()
        raise
    partial.replace(archive)
    return archive


def locate_archive(record: dict, entry: dict, archive_dir: Path | None, out: Path) -> Path:
    if archive_dir is None:
        return download(record, entry, out / "archives")
    archive = archive_dir / entry["name"]
    if not archive.is_file():
        raise Failure(f"offline build: {archive} is missing; place the recorded archive there")
    check_archive(archive, entry)
    return archive


def extract(archive: Path, entry: dict, location: Path) -> Path:
    """Extracts in the layout of `download_cef::extract_target_archive`, plus the CEF licence.

    `Release/` and `Resources/` merge into `<location>/<directory>`, next to the CMake project,
    headers and wrapper sources cef-dll-sys builds, `CREDITS.html` (Chromium credits) and
    `LICENSE.txt` (CEF's BSD-3-Clause licence) for the notices.
    """
    cef_dir = location / entry["directory"]
    staging = location / f".staging-{entry['directory']}"
    if staging.exists():
        shutil.rmtree(staging)
    staging.mkdir(parents=True)
    # Hash and extract from one open handle, so the verified bytes are the extracted bytes.
    with archive.open("rb") as file:
        check_archive_file(file, archive.name, entry)
        with tarfile.open(fileobj=file, mode="r:bz2") as tar:
            tar.extractall(staging, filter="data")
    top = staging / entry["name"].removesuffix(".tar.bz2")
    if not top.is_dir():
        raise Failure(f"{archive.name} does not contain {top.name}/")
    assembled = staging / entry["directory"]
    (top / "Release").rename(assembled)
    for item in (top / "Resources").iterdir():
        item.rename(assembled / item.name)
    for name in ("CMakeLists.txt", "cmake", "include", "libcef_dll", "CREDITS.html", "LICENSE.txt"):
        (top / name).rename(assembled / name)
    assembled.rename(cef_dir)
    shutil.rmtree(staging)
    return cef_dir


def write_json(path: Path, value: dict) -> None:
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def stamp_header(record: dict, target: str, entry: dict) -> dict:
    return {
        "target": target,
        "cef_version": record["cef_version"],
        "name": entry["name"],
        "sha1": entry["sha1"],
        "sha256": entry["sha256"],
    }


def file_manifest(cef_dir: Path) -> dict[str, dict]:
    """Size and SHA-256 of every extracted file, by path relative to `cef_dir`.

    cef-dll-sys copies the files of this directory next to the built executable, so an added,
    removed or changed file would change what ships; `verify` and build.rs compare the tree
    with this manifest.
    """
    manifest = {}
    for path in sorted(cef_dir.rglob("*")):
        relative = path.relative_to(cef_dir).as_posix()
        if path.is_file() and relative not in (STAMP_NAME, ARCHIVE_JSON_NAME):
            size, _, sha256 = digests(path)
            manifest[relative] = {"size": size, "sha256": sha256}
    return manifest


def check_prepared(record: dict, target: str, entry: dict, cef_dir: Path) -> None:
    stamp = cef_dir / STAMP_NAME
    try:
        found = json.loads(stamp.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise Failure(f"{cef_dir} was not prepared by this tool ({error}); remove it and run `prepare`") from error
    files = found.pop("files", None)
    if found != stamp_header(record, target, entry) or not isinstance(files, dict):
        raise Failure(f"{stamp} does not match {RECORD_PATH.name}; remove {cef_dir} and run `prepare`")
    actual = file_manifest(cef_dir)
    if actual != files:
        changed = sorted(name for name in files.keys() | actual.keys() if files.get(name) != actual.get(name))
        raise Failure(f"{cef_dir} differs from its manifest ({', '.join(changed[:5])}); remove it and run `prepare`")


def prepare(record: dict, target: str, out: Path, archive_dir: Path | None) -> Path:
    entry = archive_entry(record, target)
    location = versioned_location(record, out)
    cef_dir = location / entry["directory"]
    if cef_dir.exists():
        check_prepared(record, target, entry, cef_dir)
        return cef_dir
    archive = locate_archive(record, entry, archive_dir, out)
    cef_dir = extract(archive, entry, location)
    write_json(cef_dir / ARCHIVE_JSON_NAME, {"type": "minimal", "name": entry["name"], "sha1": entry["sha1"]})
    write_json(cef_dir / STAMP_NAME, {**stamp_header(record, target, entry), "files": file_manifest(cef_dir)})
    return cef_dir


def print_environment(out: Path, style: str) -> None:
    value = str(out)
    if style == "powershell":
        print(f"$env:CEF_PATH = '{value.replace(chr(39), chr(39) * 2)}'")
    elif style == "github-env":
        print(f"CEF_PATH={value}")
    else:
        print(f"export CEF_PATH='{value.replace(chr(39), chr(39) + chr(92) + chr(39) + chr(39))}'")


def main() -> int:
    if sys.version_info < (3, 11, 4):
        print(
            f"cef-fetch: Python 3.11.4 or newer is required for tarfile extraction filters; this is {platform.python_version()}",
            file=sys.stderr,
        )
        return 2
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["prepare", "verify"])
    parser.add_argument("--target", help="Rust target triple (default: the host)")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT, help="CEF_PATH to prepare (default: .build/cef)")
    parser.add_argument(
        "--archive-dir",
        type=Path,
        default=os.environ.get(ARCHIVE_DIR_VARIABLE) or None,
        help=f"directory holding the recorded archive; no download (default: ${ARCHIVE_DIR_VARIABLE})",
    )
    parser.add_argument("--format", choices=["shell", "powershell", "github-env"], default="shell")
    args = parser.parse_args()
    try:
        record = load_record()
        target = args.target or host_target()
        out = args.out.resolve()
        if args.command == "prepare":
            cef_dir = prepare(record, target, out, Path(args.archive_dir).resolve() if args.archive_dir else None)
        else:
            entry = archive_entry(record, target)
            cef_dir = versioned_location(record, out) / entry["directory"]
            check_prepared(record, target, entry, cef_dir)
    except (Failure, OSError, KeyError, tarfile.TarError) as error:
        print(f"cef-fetch: {error}", file=sys.stderr)
        return 2
    print(f"CEF {record['cef_version']} for {target}: {cef_dir}", file=sys.stderr)
    print_environment(out, args.format)
    return 0


if __name__ == "__main__":
    sys.exit(main())
