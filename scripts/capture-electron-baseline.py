#!/usr/bin/env python3
"""Capture read-only source and optional native bundle identities for E1A-01.

This metadata/hash report is not a backup or evidence of application behavior.
Git supplies tracked and nonignored untracked paths, including hidden files.
No source contents, diffs, personal application state or environment are saved.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys


class BaselineError(RuntimeError):
    """A requested baseline cannot be captured completely and safely."""


def _git(repo: Path, *arguments: str, allow_failure: bool = False) -> bytes:
    # Inherited Git routing can select a different checkout or index. Optional
    # locks are disabled so status cannot refresh the caller's index on disk.
    environment = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    environment.update(GIT_OPTIONAL_LOCKS="0", GIT_NO_LAZY_FETCH="1")
    try:
        result = subprocess.run(
            ["git", "--no-optional-locks", "-c", "core.fsmonitor=false", "-C", str(repo), *arguments],
            env=environment, capture_output=True, timeout=60,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise BaselineError(f"Git baseline query failed: {error}") from error
    if result.returncode and not allow_failure:
        raise BaselineError(f"Git baseline query failed (exit {result.returncode}).")
    return result.stdout if result.returncode == 0 else b""


def _paths(raw: bytes) -> list[str]:
    if raw and not raw.endswith(b"\0"):
        raise BaselineError("Git returned an unterminated path list.")
    return [os.fsdecode(path) for path in raw.split(b"\0") if path]


def _status(raw: bytes) -> list[dict]:
    records = _paths(raw)
    entries: list[dict] = []
    position = 0
    while position < len(records):
        record = records[position]
        if len(record) < 4 or record[2] != " ":
            raise BaselineError("Git returned an invalid porcelain status record.")
        entry = {"path": record[3:], "index_status": record[0], "worktree_status": record[1]}
        position += 1
        if "R" in record[:2] or "C" in record[:2]:
            if position == len(records):
                raise BaselineError("Git returned a rename without its original path.")
            entry["original_path"] = records[position]
            position += 1
        entries.append(entry)
    return entries


def _identity(root: Path, relative: str) -> dict:
    """Hash a regular file through no-follow parents; record links and absence.

    A changed file during hashing fails the capture. The whole report is still
    an observation over time, not an atomic repository snapshot.
    """
    parts = Path(relative).parts
    if not parts or Path(relative).is_absolute() or any(part in (".", "..") for part in parts):
        raise BaselineError(f"Invalid relative baseline path: {relative!r}")
    if not hasattr(os, "O_NOFOLLOW") or os.open not in os.supports_dir_fd:
        raise BaselineError("Baseline capture requires descriptor-relative no-follow file access.")
    entry = {"path": relative}
    directory = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        for component in parts[:-1]:
            try:
                child = os.open(component, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory)
            except FileNotFoundError:
                return {**entry, "kind": "deleted"}
            os.close(directory)
            directory = child
        try:
            before = os.stat(parts[-1], dir_fd=directory, follow_symlinks=False)
        except FileNotFoundError:
            return {**entry, "kind": "deleted"}
        if stat.S_ISLNK(before.st_mode):
            return {**entry, "kind": "symlink", "target": os.readlink(parts[-1], dir_fd=directory)}
        if stat.S_ISDIR(before.st_mode):
            return {**entry, "kind": "directory"}
        if not stat.S_ISREG(before.st_mode):
            return {**entry, "kind": "other", "mode": oct(stat.S_IMODE(before.st_mode))}
        # Nonblocking open also avoids waiting if a regular file is replaced by
        # a FIFO between stat and open. Such replacements fail below.
        descriptor = os.open(parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
        with os.fdopen(descriptor, "rb") as source:
            opened = os.fstat(source.fileno())
            if not stat.S_ISREG(opened.st_mode) or (before.st_dev, before.st_ino) != (opened.st_dev, opened.st_ino):
                raise BaselineError(f"File replaced during capture: {relative!r}")
            checksum = hashlib.sha256()
            size = 0
            while chunk := source.read(1024 * 1024):
                checksum.update(chunk)
                size += len(chunk)
            after = os.fstat(source.fileno())
        def signature(metadata: os.stat_result) -> tuple:
            return (metadata.st_dev, metadata.st_ino, metadata.st_mode, metadata.st_size,
                    metadata.st_mtime_ns, metadata.st_ctime_ns)
        if signature(before) != signature(opened) or signature(opened) != signature(after) or size != before.st_size:
            raise BaselineError(f"File changed during capture: {relative!r}")
        return {**entry, "kind": "regular", "size_bytes": size, "sha256": checksum.hexdigest(),
                "mode": oct(stat.S_IMODE(before.st_mode))}
    except OSError as error:
        raise BaselineError(f"Cannot capture path without following links: {relative!r}: {error.strerror}") from error
    finally:
        os.close(directory)


def _app_identity(app: Path) -> dict:
    app = app.absolute()
    if app.is_symlink() or not app.is_dir():
        raise BaselineError("Requested app must be an existing directory, not a symlink.")
    paths = ["Contents/Info.plist", "Contents/MacOS/PeerSpecApp", "Contents/Frameworks/libpeer_spec_ffi.dylib"]
    entries = [_identity(app, path) for path in paths]
    if any(entry["kind"] != "regular" for entry in entries):
        raise BaselineError("Requested app is missing a regular Info.plist, executable or FFI library.")
    resources = "Contents/Resources"
    if _identity(app, resources)["kind"] != "directory":
        raise BaselineError("Requested app is missing its resource directory.")
    def walk_error(error: OSError) -> None:
        raise BaselineError(f"Cannot enumerate app resources: {error.strerror}") from error
    for directory, directories, files in os.walk(app / resources, followlinks=False, onerror=walk_error):
        for name in sorted(directories + files):
            relative = (Path(directory) / name).relative_to(app).as_posix()
            entries.append(_identity(app, relative))
    return {"path": str(app), "files": sorted(entries, key=lambda entry: entry["path"])}


def _toolchains() -> list[dict]:
    identities = []
    environment = dict(os.environ)
    # rustc/cargo can be rustup shims. Missing toolchains must fail instead of
    # installing anything or accessing the network during this observation.
    environment["RUSTUP_AUTO_INSTALL"] = "0"
    commands = (("git", "--version"), ("rustc", "--version"), ("cargo", "--version"),
                ("swift", "--version"), ("xcrun", "--version"), ("xcode-select", "--version"))
    for command in commands:
        executable = shutil.which(command[0])
        entry = {"command": list(command)}
        if executable is None:
            identities.append({**entry, "status": "unavailable"})
            continue
        try:
            result = subprocess.run([executable, *command[1:]], capture_output=True, text=True,
                                    timeout=10, cwd="/", env=environment)
            entry.update(status="ok" if result.returncode == 0 else "failed", exit_code=result.returncode,
                         version=(result.stdout or result.stderr).strip())
        except (OSError, subprocess.TimeoutExpired) as error:
            entry.update(status="failed", error=str(error))
        identities.append(entry)
    return identities


def collect_baseline(repo: Path, app: Path | None = None, include_toolchains: bool = True) -> dict:
    """Collect identities without writing Git/source/app state or invoking providers.

    The requested repository must be its Git worktree root. An unborn branch is
    recorded explicitly; missing or unreadable requested inputs fail the report.
    """
    repo = repo.resolve()
    if not repo.is_dir():
        raise BaselineError("Requested repository does not exist.")
    root = _git(repo, "rev-parse", "--show-toplevel").removesuffix(b"\n")
    if Path(os.fsdecode(root)).resolve() != repo:
        raise BaselineError("Requested repository must be the Git worktree root.")
    head = _git(repo, "rev-parse", "--verify", "HEAD", allow_failure=True).decode("ascii").strip()
    if not head and not _git(repo, "symbolic-ref", "--quiet", "HEAD", allow_failure=True):
        raise BaselineError("Repository HEAD cannot be resolved.")
    tracked = set(_paths(_git(repo, "ls-files", "--cached", "-z")))
    untracked = set(_paths(_git(repo, "ls-files", "--others", "--exclude-standard", "-z")))
    status = _status(_git(repo, "status", "--porcelain=v1", "-z", "--untracked-files=all"))
    deleted = {entry["path"] for entry in status if "D" in (entry["index_status"], entry["worktree_status"])}
    files = [{**_identity(repo, path), "tracked": path in tracked or path in deleted}
             for path in sorted(tracked | untracked | deleted)]
    return {
        "schema_version": 1,
        "kind": "metadata-and-hash-report",
        "warning": "This report is not a backup; it contains no recoverable source bytes and proves no application behavior.",
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "repository": {"path": str(repo), "head": head or None, "head_state": "resolved" if head else "unborn", "status": status},
        "files": files,
        "app": _app_identity(app) if app is not None else None,
        "toolchains": _toolchains() if include_toolchains else [],
        "toolchains_requested": include_toolchains,
    }


def write_baseline(report: dict, output: Path) -> None:
    """Exclusively create the output; refuse any existing file or symlink."""
    payload = json.dumps(report, indent=2, sort_keys=True, ensure_ascii=True) + "\n"
    with output.open("x", encoding="utf-8") as destination:
        destination.write(payload)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--app", type=Path)
    parser.add_argument("--skip-toolchains", action="store_true")
    arguments = parser.parse_args()
    try:
        report = collect_baseline(arguments.repo, arguments.app, not arguments.skip_toolchains)
        write_baseline(report, arguments.output)
    except (BaselineError, OSError) as error:
        print(f"Baseline capture failed: {error}", file=sys.stderr)
        return 1
    print(f"Baseline metadata/hash report written to {arguments.output}; this is not a backup.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
