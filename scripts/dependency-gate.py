#!/usr/bin/env python3
"""Dependency gate (SPEC-008 ADR-005, REQ-059).

Subcommands:
  consistency  deny.toml matches supply-chain/policy.toml.
  cargo        cargo-deny checks for a Cargo manifest (licences, bans, sources, advisories).
  npm          an npm lockfile: exact versions, allowed registry, integrity, licence per class.
  bundle       a release artifact directory contains no system-runtime file.

Exit status 0 means the gate passed; 1 lists the violations; 2 is a usage or input error.
The policy itself is supply-chain/policy.toml; escape hatches are recorded in
supply-chain/approvals.toml. Requires Python 3.11+. The cargo advisory check fetches the RustSec
database and the yanked check reads the crates.io index, so `cargo` needs network access, unlike
the offline product build.
"""
from __future__ import annotations

import argparse
import fnmatch
import json
import re
import shutil
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
POLICY_PATH = REPO_ROOT / "supply-chain" / "policy.toml"
APPROVALS_PATH = REPO_ROOT / "supply-chain" / "approvals.toml"
DENY_PATH = REPO_ROOT / "deny.toml"
EXACT_VERSION = re.compile(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$")


@dataclass(frozen=True)
class Policy:
    shipped: frozenset[str]
    build_only_extra: frozenset[str]
    rejected: frozenset[str]
    exceptions: dict[tuple[str, str], str]  # (ecosystem, name) -> licence
    npm_registries: tuple[str, ...]
    runtime_patterns: dict[str, tuple[str, ...]]  # runtime name -> bundled file patterns
    # (ecosystem, name, version) -> licence read from the package's own files when its metadata
    # has none. A package with no licence at all grants no rights and is never clarified.
    clarifications: dict[tuple[str, str, str], str]
    cargo_registries: frozenset[str]
    # (crate "name@version", licence) of build-only per-crate licence exceptions: a licence outside
    # the shipped allowlist that cargo-deny, which has no build-only class, can admit only per crate.
    build_only_exceptions: frozenset[tuple[str, str]]
    deny_exceptions: frozenset[str]  # "advisory <id>", "clarify <crate>", "skip <crate>" approved in approvals.toml

    @staticmethod
    def load(path: Path = POLICY_PATH, approvals: Path = APPROVALS_PATH) -> "Policy":
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        recorded = tomllib.loads(approvals.read_text(encoding="utf-8")) if approvals.is_file() else {}
        exceptions = {
            (entry["ecosystem"], name): entry["license"]
            for entry in data.get("weak-copyleft-exception", [])
            for name in entry["names"]
        }
        return Policy(
            shipped=frozenset(data["licenses"]["shipped"]),
            build_only_extra=frozenset(data["licenses"]["build-only-extra"]),
            rejected=frozenset(data["licenses"]["rejected"]),
            exceptions=exceptions,
            npm_registries=tuple(data["sources"]["npm-registries"]),
            runtime_patterns={
                runtime["name"]: tuple(runtime["bundled-file-patterns"])
                for runtime in data.get("system-runtime", [])
            },
            clarifications={
                (entry["ecosystem"], entry["name"], entry["version"]): entry["license"]
                for entry in data.get("license-clarification", [])
                if entry.get("license-files")
            },
            cargo_registries=frozenset(data["sources"]["cargo-registries"]),
            build_only_exceptions=frozenset(
                (entry["crate"], entry["license"])
                for entry in data.get("build-only-license-exception", [])
                if entry.get("reason") and entry.get("approval")
            ),
            deny_exceptions=frozenset(entry["id"] for entry in recorded.get("deny-exception", []) if entry.get("reason")),
        )


# SPDX expressions -----------------------------------------------------------------------------

TOKEN = re.compile(r"\s*(\(|\)|[A-Za-z0-9.+-]+(?:\s+WITH\s+[A-Za-z0-9.+-]+)?)")


def spdx_tokens(expression: str) -> list[str]:
    tokens, position = [], 0
    while position < len(expression):
        if expression[position:].strip() == "":
            break
        match = TOKEN.match(expression, position)
        if not match:
            raise ValueError(f"unparsable licence expression: {expression!r}")
        tokens.append(re.sub(r"\s+", " ", match.group(1)))
        position = match.end()
    return tokens


def spdx_satisfied(expression: str, allowed: frozenset[str]) -> bool:
    """True when the expression can be satisfied using only `allowed` identifiers.

    Grammar: or := and ("OR" and)*; and := atom ("AND" atom)*; atom := id | "(" or ")".
    Operators are upper case, as SPDX requires. The legacy npm/Cargo form "MIT/Apache-2.0" is
    read as OR.
    """
    tokens = spdx_tokens(expression.replace("/", " OR "))
    position = 0

    def parse_or() -> bool:
        nonlocal position
        result = parse_and()
        while position < len(tokens) and tokens[position] == "OR":
            position += 1
            right = parse_and()
            result = result or right
        return result

    def parse_and() -> bool:
        nonlocal position
        result = parse_atom()
        while position < len(tokens) and tokens[position] == "AND":
            position += 1
            right = parse_atom()
            result = result and right
        return result

    def parse_atom() -> bool:
        nonlocal position
        if position >= len(tokens):
            raise ValueError(f"incomplete licence expression: {expression!r}")
        token = tokens[position]
        position += 1
        if token.upper() in ("AND", "OR", "WITH", ")"):
            raise ValueError(f"operator where a licence was expected in {expression!r}")
        if token == "(":
            result = parse_or()
            if position >= len(tokens) or tokens[position] != ")":
                raise ValueError(f"unbalanced licence expression: {expression!r}")
            position += 1
            return result
        return token in allowed

    result = parse_or()
    if position != len(tokens):
        raise ValueError(f"trailing tokens in licence expression: {expression!r}")
    return result


# consistency ----------------------------------------------------------------------------------

def check_consistency(policy: Policy, deny_path: Path = DENY_PATH) -> list[str]:
    deny = tomllib.loads(deny_path.read_text(encoding="utf-8"))
    errors = []
    allow = frozenset(deny["licenses"]["allow"])
    if allow != policy.shipped:
        errors.append(
            "deny.toml [licenses].allow differs from the shipped allowlist: "
            f"only in deny.toml {sorted(allow - policy.shipped)}, "
            f"only in policy {sorted(policy.shipped - allow)}"
        )
    deny_exceptions = {
        (entry["crate"], licence) for entry in deny["licenses"].get("exceptions", []) for licence in entry["allow"]
    }
    policy_exceptions = {(name, licence) for (eco, name), licence in policy.exceptions.items() if eco == "cargo"}
    policy_exceptions |= policy.build_only_exceptions
    if deny_exceptions != policy_exceptions:
        errors.append(
            "deny.toml licence exceptions differ from policy cargo and build-only exceptions: "
            f"only in deny.toml {sorted(deny_exceptions - policy_exceptions)}, "
            f"only in policy {sorted(policy_exceptions - deny_exceptions)}"
        )
    # "Rejected" must stay true: no allowlist or exception may admit a rejected licence family.
    admitted = policy.shipped | policy.build_only_extra | set(policy.exceptions.values()) | set(policy.clarifications.values()) | {licence for _, licence in policy.build_only_exceptions}
    for licence in sorted(admitted):
        if any(licence == rejected or licence.startswith(f"{rejected}-") or licence.startswith(f"{rejected}+") for rejected in policy.rejected):
            errors.append(f"supply-chain/policy.toml admits the rejected licence {licence}")
    registries = frozenset(deny.get("sources", {}).get("allow-registry", []))
    if registries != policy.cargo_registries:
        errors.append(f"deny.toml [sources].allow-registry {sorted(registries)} differs from the policy {sorted(policy.cargo_registries)}")
    # Escape hatches in deny.toml need an entry in the approval record.
    recorded = policy.deny_exceptions
    escapes = [f"advisory {entry if isinstance(entry, str) else entry.get('id') or entry.get('crate')}" for entry in deny.get("advisories", {}).get("ignore", [])]
    escapes += [f"clarify {entry.get('crate')}" for entry in deny.get("licenses", {}).get("clarify", [])]
    for key in ("skip", "skip-tree"):
        escapes += [f"{key} {entry if isinstance(entry, str) else entry.get('crate')}" for entry in deny.get("bans", {}).get(key, [])]
    for escape in escapes:
        if escape not in recorded:
            errors.append(f"deny.toml {escape} has no [[deny-exception]] entry in supply-chain/approvals.toml")
    return errors


# cargo ----------------------------------------------------------------------------------------

def run_cargo_deny(manifest: Path, checks: list[str]) -> int:
    """cargo-deny reads `deny.toml` from the manifest directory or its ancestors."""
    cargo = shutil.which("cargo")
    if cargo is None:
        print("cargo is unavailable", file=sys.stderr)
        return 2
    command = [cargo, "deny", "--color", "never", "--manifest-path", str(manifest), "--locked", "check", *checks]
    try:
        return subprocess.run(command, check=False).returncode
    except OSError as error:
        print(f"cargo-deny could not start: {error}", file=sys.stderr)
        return 2


# npm ------------------------------------------------------------------------------------------

def check_npm(lockfile: Path, policy: Policy) -> list[str]:
    lock = json.loads(lockfile.read_text(encoding="utf-8"))
    errors: list[str] = []
    if lock.get("lockfileVersion") != 3:
        errors.append(f"{lockfile}: lockfileVersion must be 3")
        return errors
    packages = lock.get("packages")
    if not isinstance(packages, dict) or "" not in packages:
        return [f"{lockfile}: no `packages` map with a root entry; regenerate the lockfile with npm 7 or later"]
    root = packages[""]
    for section in ("dependencies", "devDependencies", "optionalDependencies"):
        for name, spec in root.get(section, {}).items():
            if not EXACT_VERSION.match(spec):
                errors.append(f"{name}: {section} must pin an exact version, not {spec!r}")
    for path, package in packages.items():
        if path == "" or package.get("link"):
            continue
        # An aliased dependency (`npm:real@x`) records the real name; the path holds the alias.
        name = package.get("name") or path.rsplit("node_modules/", 1)[-1]
        version = package.get("version", "?")
        label = f"{name}@{version}"
        resolved = package.get("resolved", "")
        if not any(resolved.startswith(registry) for registry in policy.npm_registries):
            errors.append(f"{label}: resolved outside the allowed registries: {resolved or 'missing'}")
        if not any(part.startswith("sha512-") for part in package.get("integrity", "").split()):
            errors.append(f"{label}: missing sha512 integrity")
        licence = package.get("license")
        # Not an SPDX expression (absent, an object, "SEE LICENSE IN ...", "UNLICENSED"): only a
        # recorded clarification of the licence in the package's files can admit it.
        if not isinstance(licence, str) or not licence.strip() or licence.startswith("SEE LICENSE IN") or licence == "UNLICENSED":
            licence = policy.clarifications.get(("npm", name, version))
        if not licence:
            errors.append(
                f"{label}: no SPDX licence recorded in the lockfile; if the package ships a licence file, "
                "add a [[license-clarification]] to supply-chain/policy.toml"
            )
            continue
        # npm marks packages reachable only through devDependencies as `dev`. The policy requires
        # everything bundled into the application to be a `dependencies` entry (policy.toml).
        build_only = bool(package.get("dev"))
        allowed = policy.shipped | (policy.build_only_extra if build_only else frozenset())
        exception = policy.exceptions.get(("npm", name))
        if exception:
            allowed = allowed | {exception}
        try:
            satisfied = spdx_satisfied(licence, allowed)
        except ValueError as error:
            errors.append(f"{label}: {error}")
            continue
        if not satisfied:
            kind = "build-only" if build_only else "shipped"
            errors.append(f"{label}: licence {licence!r} is not allowed for a {kind} component")
    return errors


# bundle ---------------------------------------------------------------------------------------

def archive_members(path: Path) -> list[str] | None:
    """Member names of a zip, tar or Debian package; None when the file is not such an archive."""
    import io
    import tarfile
    import zipfile

    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as archive:
            return archive.namelist()
    if path.suffix == ".deb":
        data = path.read_bytes()
        if not data.startswith(b"!<arch>\n"):
            return None
        members, offset = [], 8
        while offset + 60 <= len(data):  # ar headers are 60 bytes: name(16) ... size(10) at 48
            name = data[offset:offset + 16].decode("ascii", "replace").strip().rstrip("/")
            size = int(data[offset + 48:offset + 58].decode("ascii").strip())
            body = data[offset + 60:offset + 60 + size]
            if name.startswith(("data.tar", "control.tar")):
                with tarfile.open(fileobj=io.BytesIO(body)) as inner:
                    members += [f"{name}/{member}" for member in inner.getnames()]
            offset += 60 + size + (size % 2)
        return members
    if tarfile.is_tarfile(path):
        with tarfile.open(path) as archive:
            return archive.getnames()
    return None


def check_bundle(root: Path, policy: Policy) -> list[str]:
    """Fail on any file, or any member of a zip, tar or .deb, that is a system runtime (D23)."""
    errors = []

    def match(display: str, name: str) -> None:
        lowered = name.lower()
        for runtime, patterns in policy.runtime_patterns.items():
            if any(fnmatch.fnmatchcase(lowered, pattern.lower()) for pattern in patterns):
                errors.append(f"{display}: bundles the system runtime {runtime}")

    for item in sorted(root.rglob("*")):
        relative = item.relative_to(root).as_posix()
        if item.name.lower().endswith(".appimage"):
            errors.append(f"{relative}: AppImage artifacts are not produced (D23); they bundle WebKitGTK and GTK")
        match(relative, item.name)
        if item.is_file():
            members = archive_members(item)
            for member in members or []:
                match(f"{relative}!{member}", member.rsplit("/", 1)[-1])
    return errors


def report(errors: list[str], success: str) -> int:
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        print(f"dependency gate failed: {len(errors)} violation(s)", file=sys.stderr)
        return 1
    print(success)
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--policy", type=Path, default=POLICY_PATH)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("consistency")
    cargo = commands.add_parser("cargo")
    cargo.add_argument("--manifest-path", type=Path, default=REPO_ROOT / "Cargo.toml")
    cargo.add_argument("checks", nargs="*", default=["advisories", "licenses", "bans", "sources"])
    npm = commands.add_parser("npm")
    npm.add_argument("lockfile", type=Path)
    bundle = commands.add_parser("bundle")
    bundle.add_argument("directory", type=Path)
    args = parser.parse_args()

    try:
        policy = Policy.load(args.policy)
    except (OSError, KeyError, tomllib.TOMLDecodeError) as error:
        print(f"cannot read the gate policy {args.policy}: {error}", file=sys.stderr)
        return 2
    if args.command == "consistency":
        return report(check_consistency(policy), "deny.toml matches the gate policy")
    if args.command == "cargo":
        consistency = check_consistency(policy)
        if consistency:
            return report(consistency, "")
        return run_cargo_deny(args.manifest_path, args.checks)
    if args.command == "npm":
        if not args.lockfile.is_file():
            print(f"missing npm lockfile: {args.lockfile}", file=sys.stderr)
            return 2
        return report(check_npm(args.lockfile, policy), f"npm lockfile passes the gate: {args.lockfile}")
    if not args.directory.is_dir():
        print(f"missing artifact directory: {args.directory}", file=sys.stderr)
        return 2
    return report(check_bundle(args.directory, policy), f"no system runtime bundled in {args.directory}")


if __name__ == "__main__":
    sys.exit(main())
