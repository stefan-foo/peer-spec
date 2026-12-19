#!/usr/bin/env python3
"""Release inventory, third-party notices and SBOM per target (SPEC-008 T5.1; REQ-058.4, REQ-059.4).

Subcommands:
  verify-renderer  vendor/renderer matches its manifest and the audited pins.
  inventory        write inventory.json and rust-license-inventory.tsv for one target.
  notices          write LICENSE, THIRD_PARTY_NOTICES.txt and RUST_NOTICES.txt for one target.
  sbom             write a CycloneDX 1.5 SBOM (sbom.cdx.json) for one target.
  all              verify-renderer, then the three outputs above.

The shipped package set of a target is computed, not listed by hand:
- Rust: `cargo tree -e normal --target <target>` for the target's shipped workspace crates
  (supply-chain/policy.toml, `[[release-target]]`): their normal (not build or dev) dependencies
  with the features Cargo's resolver 2 enables for those crates on that target. `cargo metadata`
  merges features across build and normal dependencies (a build tool's TLS stack would look
  shipped), so it only supplies each package's licence fields. Build scripts, download tools and
  generators are build-only and left out. Proc-macro crates stay listed, as before. Cargo
  evaluates their own dependencies for the host, so run a target's inventory on that target's OS.
  Every package is read from its `.crate` archive in Cargo's registry cache and checked against the
  SHA-256 in Cargo.lock; no extracted source cache is needed (`cargo fetch --locked` fills it).
- npm: the production (non-`dev`) packages of desktop/package-lock.json for the target's OS and
  CPU, with licence files from `npm ci --ignore-scripts` output (desktop/node_modules).
- Desktop vendored modules, checked against the source and licence hashes in `[[desktop-vendor]]`.
- The vendored renderer (vendor/renderer/manifest.json), verified against its hashes and pins.
- The CEF distribution where the target ships it (`[[binary-distribution]]`), with LICENSE.txt and
  CREDITS.html from the prepared tree (tools/cef-fetch).
- System runtimes of the target's OS (`[[system-runtime]]`), listed as external, never bundled.

A licence text that is not in the archive comes only from a version-pinned
`[[license-text-fallback]]` and a hash-pinned `[[license-text]]` in the policy; a missing text fails
the step. Output goes under .build/release/<target>/ (not into vendor/). Python 3.11+, standard
library only. Exit status: 0 success, 1 the inventory has violations, 2 usage or input error.
"""
from __future__ import annotations

import argparse
import base64
import datetime
import hashlib
import importlib.util
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tomllib
import urllib.parse
import uuid
from dataclasses import dataclass, field
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
POLICY_PATH = REPO_ROOT / "supply-chain" / "policy.toml"
RENDERER_DIR = REPO_ROOT / "vendor" / "renderer"
NPM_PROJECT = REPO_ROOT / "desktop"
OUTPUT_ROOT = REPO_ROOT / ".build" / "release"
PRODUCT = "PeerSpec"
PRODUCT_LICENSE_ID = "LicenseRef-Peer-Spec"
PRODUCT_LICENSE_FILE = "LICENSE"
MAX_NOTICE_FILE_BYTES = 2 * 1024 * 1024
LICENSE_FILE = re.compile(
    r"^(?:licen[sc]e(?:[-._].*)?|copying(?:[-.].*)?|notice(?:[-.].*)?|"
    r"unlicense(?:[-.].*)?|patents?(?:[-.].*)?)$",
    re.IGNORECASE,
)
NPM_OS = {"windows": "win32", "linux": "linux", "macos": "darwin"}
NPM_CPU = {"x86_64": "x64", "aarch64": "arm64"}


def load_sibling(name: str, filename: str, base: Path = REPO_ROOT / "scripts"):
    """Import a script whose file name is not a module name (dataclasses need the registry entry)."""
    spec = importlib.util.spec_from_file_location(name, base / filename)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


gate = load_sibling("dependency_gate", "dependency-gate.py")


class InventoryError(Exception):
    """A violation or unreadable input; the message says what to fix."""


# Model -----------------------------------------------------------------------------------------

@dataclass
class Component:
    """One shipped component with the licence evidence the notices print."""

    ecosystem: str  # cargo, npm, desktop-vendor, renderer, binary-distribution, system-runtime
    name: str
    version: str
    license: str
    purl: str = ""
    source: str = ""
    repository: str = ""
    description: str = ""
    checksum: tuple[str, str] | None = None  # (algorithm, hex)
    # (file name, normalised text) of licence and notice files, printed in the notices.
    texts: list[tuple[str, str]] = field(default_factory=list)
    provenance: str = ""
    readme: tuple[str, str] | None = None
    notes: list[str] = field(default_factory=list)
    dependencies: list[str] = field(default_factory=list)  # purls of shipped dependencies
    properties: dict[str, str] = field(default_factory=dict)

    @property
    def ref(self) -> str:
        return self.purl or (f"{self.ecosystem}:{self.name}@{self.version}" if self.version else f"{self.ecosystem}:{self.name}")


@dataclass
class Model:
    """Everything shipped for one target, plus what was left out as build-only."""

    target: str
    product: str
    version: str
    lock_sha256: str
    product_license: bytes
    workspace: list[Component] = field(default_factory=list)
    rust: list[Component] = field(default_factory=list)
    npm: list[Component] = field(default_factory=list)
    desktop_vendor: list[Component] = field(default_factory=list)
    renderer: list[Component] = field(default_factory=list)
    binary_distributions: list[Component] = field(default_factory=list)
    system_runtimes: list[Component] = field(default_factory=list)
    # Registry packages Cargo resolved for the target that this release does not ship: build-only
    # (build scripts, download tools) or belonging to another product of the workspace.
    not_shipped_crates: list[str] = field(default_factory=list)
    root_dependencies: list[str] = field(default_factory=list)
    cef_notice_files: dict[str, bytes] = field(default_factory=dict)
    complete: bool = True
    incomplete_reasons: list[str] = field(default_factory=list)


def normalize_text(raw: bytes, label: str) -> str:
    try:
        text = raw.decode("utf-8-sig")
    except UnicodeDecodeError as error:
        raise InventoryError(f"{label} is not UTF-8 text: {error}") from error
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    return text.rstrip("\n") + "\n"


def sha256_hex(data: bytes | str) -> str:
    return hashlib.sha256(data.encode("utf-8") if isinstance(data, str) else data).hexdigest()


def purl_quote(value: str) -> str:
    return urllib.parse.quote(value, safe="")


def spdx_expression(license_value: str) -> str:
    """Cargo still allows `MIT/Apache-2.0`; SPDX and CycloneDX need OR."""
    return " ".join(license_value.replace("/", " OR ").split())


# Policy ----------------------------------------------------------------------------------------

@dataclass(frozen=True)
class ReleasePolicy:
    raw: dict
    gate: "gate.Policy"
    texts: dict[str, str]  # SPDX id -> verified canonical text
    fallbacks: dict[str, list[str]]  # "name@version" -> licence ids with canonical text

    @staticmethod
    def load(path: Path = POLICY_PATH, repo_root: Path = REPO_ROOT) -> "ReleasePolicy":
        try:
            raw = tomllib.loads(path.read_text(encoding="utf-8"))
            gate_policy = gate.Policy.load(path, repo_root / "supply-chain" / "approvals.toml")
        except (OSError, KeyError, tomllib.TOMLDecodeError) as error:
            raise InventoryError(f"cannot read the policy {path}: {error}") from error
        texts: dict[str, str] = {}
        for entry in raw.get("license-text", []):
            file = repo_root / entry["file"]
            try:
                data = file.read_bytes()
            except OSError as error:
                raise InventoryError(f"canonical licence text {entry['file']} is unreadable: {error}") from error
            if sha256_hex(data) != entry["sha256"]:
                raise InventoryError(f"canonical licence text {entry['file']} does not match the SHA-256 pinned in the policy")
            texts[entry["license"]] = normalize_text(data, entry["file"])
        fallbacks: dict[str, list[str]] = {}
        for entry in raw.get("license-text-fallback", []):
            for crate in entry["crates"]:
                fallbacks[crate] = list(entry["licenses"])
        return ReleasePolicy(raw, gate_policy, texts, fallbacks)

    def release_target(self, target: str) -> dict:
        for entry in self.raw.get("release-target", []):
            if entry["target"] == target:
                return entry
        known = ", ".join(entry["target"] for entry in self.raw.get("release-target", []))
        raise InventoryError(f"no [[release-target]] for {target} in supply-chain/policy.toml; known targets: {known}")


# Rust ------------------------------------------------------------------------------------------

def run_cargo(command: list[str], what: str) -> str:
    try:
        result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", check=False)
    except OSError as error:
        raise InventoryError(f"cargo could not start: {error}") from error
    if result.returncode != 0:
        raise InventoryError(
            f"{what} failed: {result.stderr.strip()}\n"
            "Run `cargo fetch --locked` once so the offline registry index and crates are present."
        )
    return result.stdout


def cargo_metadata(cargo: str, manifest: Path) -> dict:
    """Package records (licence, source, description) of every locked package; its resolve is not used."""
    return json.loads(run_cargo(
        [cargo, "metadata", "--format-version", "1", "--locked", "--offline", "--manifest-path", str(manifest)],
        "cargo metadata"))


def cargo_tree(cargo: str, manifest: Path, target: str, shipped_crates: list[str]) -> str:
    """Normal-dependency tree of the shipped crates for the target, one `<depth><name> v<version>` per line."""
    command = [cargo, "tree", "--locked", "--offline", "--manifest-path", str(manifest), "--target", target,
               "--edges", "normal", "--prefix", "depth", "--format", "{p}", "--color", "never"]
    for name in shipped_crates:
        command += ["--package", name]
    return run_cargo(command, f"cargo tree for {target}")


CARGO_TREE_LINE = re.compile(r"^(\d+)(\S+) v(\S+)(?: .*)?$")


def parse_cargo_tree(text: str) -> tuple[list[tuple[str, str]], dict[tuple[str, str], set[tuple[str, str]]]]:
    """(roots, normal dependency edges) by (name, version) from `cargo tree --prefix depth` output.

    A package Cargo already printed is marked `(*)` and its dependencies are listed only at the
    first occurrence, so the edges come from every line's parent, not from the repeated subtree.
    """
    roots: list[tuple[str, str]] = []
    edges: dict[tuple[str, str], set[tuple[str, str]]] = {}
    parents: list[tuple[str, str]] = []
    for line in text.splitlines():
        if not line.strip():
            continue
        match = CARGO_TREE_LINE.match(line.strip())
        if match is None:
            raise InventoryError(f"cannot read the cargo tree line {line!r}")
        depth, node = int(match.group(1)), (match.group(2), match.group(3))
        if depth > len(parents):
            raise InventoryError(f"cargo tree line {line!r} skips a depth level")
        del parents[depth:]
        edges.setdefault(node, set())
        if depth == 0:
            roots.append(node)
        else:
            edges[parents[-1]].add(node)
        parents.append(node)
    return roots, edges


def lock_checksums(lock_path: Path) -> dict[tuple[str, str], str]:
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    return {(package["name"], package["version"]): package["checksum"]
            for package in lock.get("package", []) if package.get("checksum")}


def crate_archive(cargo_home: Path, name: str, version: str) -> Path:
    cache = cargo_home / "registry" / "cache"
    found = sorted(path for index in (cache.iterdir() if cache.is_dir() else [])
                   for path in [index / f"{name}-{version}.crate"] if path.is_file())
    if not found:
        raise InventoryError(
            f"{name} {version}: no .crate archive in {cache}. Run `cargo fetch --locked`, "
            "or set CARGO_HOME / --cargo-home to the Cargo home that holds the locked crates."
        )
    return found[0]


@dataclass(frozen=True)
class CrateContents:
    manifest: dict
    license_files: list[tuple[str, bytes]]
    readme: tuple[str, bytes] | None


def read_crate(path: Path, name: str, version: str, expected_checksum: str) -> CrateContents:
    """Read licence files, the manifest and the README from a verified `.crate` archive."""
    data = path.read_bytes()
    actual = sha256_hex(data)
    if actual != expected_checksum:
        raise InventoryError(
            f"{name} {version}: {path.name} has SHA-256 {actual}, Cargo.lock records {expected_checksum}; "
            "delete the cached archive and run `cargo fetch --locked`."
        )
    prefix = f"{name}-{version}/"
    members: dict[str, bytes] = {}
    try:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
            names = {member.name: member for member in archive.getmembers()
                     if member.isfile() and member.name.startswith(prefix)}

            def read(relative: str) -> bytes | None:
                member = names.get(prefix + relative)
                if member is None or member.size > MAX_NOTICE_FILE_BYTES:
                    return None
                return archive.extractfile(member).read()

            for full in names:
                relative = full[len(prefix):]
                # Licence, notice, README and manifest files sit at the top of the archive.
                if "/" not in relative and (relative == "Cargo.toml" or LICENSE_FILE.match(relative)
                                            or relative.upper().startswith("README")):
                    content = read(relative)
                    if content is not None:
                        members[relative] = content
            manifest_bytes = members.get("Cargo.toml")
            declared = tomllib.loads(manifest_bytes.decode("utf-8")).get("package", {}).get("license-file") if manifest_bytes else None
            if isinstance(declared, str) and declared not in members:
                content = read(declared)
                if content is not None:
                    members[declared] = content
    except (tarfile.TarError, OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise InventoryError(f"{name} {version}: {path.name} is not a readable crate archive: {error}") from error
    if "Cargo.toml" not in members:
        raise InventoryError(f"{name} {version}: {path.name} has no Cargo.toml")
    manifest = tomllib.loads(members["Cargo.toml"].decode("utf-8"))
    package = manifest.get("package", {})
    if (package.get("name"), package.get("version")) != (name, version):
        raise InventoryError(f"{name} {version}: {path.name} contains {package.get('name')} {package.get('version')}")
    found = sorted((relative for relative in members if "/" not in relative and LICENSE_FILE.match(relative)), key=str.casefold)
    declared = package.get("license-file")
    if isinstance(declared, str) and declared in members and declared not in found:
        found.append(declared)
    readme_name = package.get("readme") if isinstance(package.get("readme"), str) else "README.md"
    readme = (readme_name, members[readme_name]) if readme_name in members else None
    if readme is None:
        alternatives = sorted(relative for relative in members if "/" not in relative and relative.upper().startswith("README"))
        readme = (alternatives[0], members[alternatives[0]]) if alternatives else None
    return CrateContents(manifest, [(item, members[item]) for item in found], readme)


def shipped_graph(metadata: dict, tree: str, shipped_crates: list[str]) -> tuple[dict[str, dict], dict[str, set[str]], set[str]]:
    """Packages by id, shipped dependency edges and the shipped id set.

    The shipped set and its edges are the normal dependencies in the `cargo tree` output for the
    target: build-dependencies and dev-dependencies are build-only, and a package has the features
    resolver 2 enables for the shipped crates, not the union `cargo metadata` resolves.
    """
    packages = {package["id"]: package for package in metadata["packages"]}
    by_version: dict[tuple[str, str], list[str]] = {}
    for package in packages.values():
        by_version.setdefault((package["name"], package["version"]), []).append(package["id"])
    members = {packages[member]["name"]: member for member in metadata["workspace_members"]}
    missing = [name for name in shipped_crates if name not in members]
    if missing:
        raise InventoryError(f"shipped crate(s) {missing} are not workspace members; members are {sorted(members)}")
    roots, tree_edges = parse_cargo_tree(tree)
    if {name for name, _ in roots} != set(shipped_crates):
        raise InventoryError(f"cargo tree roots {[name for name, _ in roots]} are not the shipped crates {shipped_crates}")

    def package_id(node: tuple[str, str]) -> str:
        ids = by_version.get(node, [])
        if len(ids) != 1:
            raise InventoryError(f"cargo tree lists {node[0]} {node[1]}, which cargo metadata "
                                 + ("does not know" if not ids else "lists more than once"))
        return ids[0]

    edges = {package_id(node): {package_id(child) for child in children} for node, children in tree_edges.items()}
    return packages, edges, set(edges)


def cargo_purl(name: str, version: str) -> str:
    return f"pkg:cargo/{purl_quote(name)}@{purl_quote(version)}"


def rust_components(metadata: dict, tree: str, lock_path: Path, shipped_crates: list[str], cargo_home: Path,
                    policy: ReleasePolicy) -> tuple[list[Component], list[Component], list[str], list[str]]:
    """(first-party components, registry components, build-only crate names, violations)."""
    packages, edges, shipped = shipped_graph(metadata, tree, shipped_crates)
    checksums = lock_checksums(lock_path)
    registries = policy.gate.cargo_registries
    errors: list[str] = []
    workspace: list[Component] = []
    registry: list[Component] = []
    for package_id in sorted(shipped, key=lambda item: (packages[item]["name"], packages[item]["version"])):
        package = packages[package_id]
        name, version = package["name"], package["version"]
        purl = cargo_purl(name, version)
        dependencies = sorted(cargo_purl(packages[item]["name"], packages[item]["version"]) for item in edges.get(package_id, ()))
        source = package.get("source")
        if source is None:
            if package_id in metadata["workspace_members"]:
                workspace.append(Component("cargo", name, version, PRODUCT_LICENSE_ID, purl=purl, dependencies=dependencies,
                                           description=package.get("description") or ""))
                continue
            errors.append(f"{name} {version}: a path dependency outside the workspace ships; only registry packages may")
            continue
        if not source.startswith("registry+") or source.removeprefix("registry+") not in registries:
            errors.append(f"{name} {version}: source {source} is not an allowed registry")
            continue
        try:
            registry.append(registry_component(package, source, purl, dependencies, checksums, cargo_home, policy))
        except InventoryError as error:
            errors.append(str(error))
    build_only = sorted({f"{item['name']} {item['version']}" for item in packages.values()
                         if item["id"] not in shipped and item.get("source")})
    return workspace, registry, build_only, errors


def registry_component(package: dict, source: str, purl: str, dependencies: list[str],
                       checksums: dict[tuple[str, str], str], cargo_home: Path, policy: ReleasePolicy) -> Component:
    name, version = package["name"], package["version"]
    checksum = checksums.get((name, version))
    if checksum is None:
        raise InventoryError(f"{name} {version}: Cargo.lock records no checksum")
    license_value = package.get("license")
    if not license_value:
        raise InventoryError(f"{name} {version}: Cargo.toml declares no licence expression; the user decides on it")
    expression = spdx_expression(license_value)
    allowed = set(policy.gate.shipped)
    exception = policy.gate.exceptions.get(("cargo", name))
    if exception:
        allowed.add(exception)
    try:
        permitted = gate.spdx_satisfied(expression, frozenset(allowed))
    except ValueError as error:
        raise InventoryError(f"{name} {version}: {error}") from error
    if not permitted:
        raise InventoryError(f"{name} {version}: licence {expression!r} is not allowed for a shipped component")
    contents = read_crate(crate_archive(cargo_home, name, version), name, version, checksum)
    component = Component(
        "cargo", name, version, expression, purl=purl, source=source,
        repository=package.get("repository") or "", description=" ".join((package.get("description") or "").split()),
        checksum=("SHA-256", checksum), dependencies=dependencies,
    )
    component.properties["peerspec:crate-url"] = f"https://crates.io/crates/{name}/{version}"
    if contents.license_files:
        component.provenance = "crate archive license/notice files"
        component.texts = [(file, normalize_text(raw, f"{name} {version} {file}")) for file, raw in contents.license_files]
    else:
        identifiers = policy.fallbacks.get(f"{name}@{version}")
        if not identifiers:
            raise InventoryError(
                f"{name} {version}: the .crate archive has no licence or notice file and the policy has no "
                f"[[license-text-fallback]] for {name}@{version}. Add one only after reading the package's licence "
                "(never invent text); until then this crate cannot ship."
            )
        absent = [item for item in identifiers if item not in policy.texts]
        if absent:
            raise InventoryError(f"{name} {version}: no canonical [[license-text]] for {absent}")
        try:
            sufficient = gate.spdx_satisfied(expression, frozenset(identifiers))
        except ValueError as error:
            raise InventoryError(f"{name} {version}: {error}") from error
        if not sufficient:
            raise InventoryError(f"{name} {version}: fallback licences {identifiers} do not satisfy {expression!r}")
        component.provenance = "canonical SPDX text; the crate archive omitted license/notice files"
        component.texts = [(f"{identifier} (canonical text)", policy.texts[identifier]) for identifier in identifiers]
        if contents.readme is not None:
            component.readme = (contents.readme[0], normalize_text(contents.readme[1], f"{name} {version} {contents.readme[0]}"))
        authors = contents.manifest.get("package", {}).get("authors") or []
        if authors:
            component.notes.append("Authors: " + json.dumps(authors, ensure_ascii=False))
    if "MPL-2.0" in re.split(r"[\s()]+", expression):
        component.notes.append(f"MPL-2.0 package used unmodified from its registry source: {component.properties['peerspec:crate-url']}")
    if exception:
        component.notes.append(f"Weak-copyleft exception ({exception}): unmodified and replaceable (supply-chain/policy.toml).")
    return component


# npm -------------------------------------------------------------------------------------------

def npm_components(lockfile: Path, node_modules_root: Path, os_name: str, cpu: str) -> list[Component]:
    """Production packages of the lockfile that apply to the target, with licence files from disk."""
    lock = json.loads(lockfile.read_text(encoding="utf-8"))
    packages = lock["packages"]
    wanted_os, wanted_cpu = NPM_OS[os_name], NPM_CPU.get(cpu, cpu)
    shipped: dict[str, dict] = {}
    for key, package in packages.items():
        if not key or package.get("dev") or package.get("link"):
            continue
        if package.get("os") and wanted_os not in package["os"]:
            continue
        if package.get("cpu") and wanted_cpu not in package["cpu"]:
            continue
        shipped[key] = package

    def resolve(parent: str, dependency: str) -> str | None:
        """Node resolution over the lockfile's flat paths: nearest enclosing node_modules first."""
        location = parent
        while True:
            candidate = f"{location}/node_modules/{dependency}" if location else f"node_modules/{dependency}"
            if candidate in packages:
                return candidate
            if not location:
                return None
            location = location.rsplit("/node_modules/", 1)[0] if "/node_modules/" in location else ""

    components: list[Component] = []
    for key in sorted(shipped):
        package = shipped[key]
        name = package.get("name") or key.rsplit("node_modules/", 1)[-1]
        version = package["version"]
        license_value = package.get("license")
        if not isinstance(license_value, str) or not license_value.strip():
            raise InventoryError(f"{name}@{version}: the lockfile records no SPDX licence")
        directory = node_modules_root.parent / key
        manifest_path = directory / "package.json"
        if not manifest_path.is_file():
            raise InventoryError(
                f"{name}@{version}: {directory} is missing; run `npm ci --ignore-scripts --prefix desktop` "
                "or pass --node-modules to the installed tree"
            )
        installed = json.loads(manifest_path.read_text(encoding="utf-8"))
        if installed.get("version") != version:
            raise InventoryError(f"{name}@{version}: the installed package is version {installed.get('version')}; reinstall from the lockfile")
        files = sorted((item for item in directory.iterdir() if item.is_file() and LICENSE_FILE.match(item.name)),
                       key=lambda item: item.name.casefold())
        if not files:
            raise InventoryError(f"{name}@{version}: the package has no licence file; the user decides how it ships")
        scope, _, bare = name.rpartition("/")
        purl = f"pkg:npm/{purl_quote(scope)}/{purl_quote(bare)}@{purl_quote(version)}" if scope else f"pkg:npm/{purl_quote(bare)}@{purl_quote(version)}"
        component = Component(
            "npm", name, version, spdx_expression(license_value), purl=purl, source=package.get("resolved", ""),
            description=installed.get("description") or "",
            texts=[(item.name, normalize_text(item.read_bytes(), f"{name}@{version} {item.name}")) for item in files],
            provenance="package license/notice files",
        )
        integrity = next((part for part in package.get("integrity", "").split() if part.startswith("sha512-")), None)
        if integrity:
            component.checksum = ("SHA-512", base64.b64decode(integrity.removeprefix("sha512-")).hex())
        repository = installed.get("repository")
        component.repository = repository.get("url", "") if isinstance(repository, dict) else (repository or "")
        for dependency in sorted(package.get("dependencies", {})) + sorted(package.get("optionalDependencies", {})):
            resolved = resolve(key, dependency)
            if resolved in shipped:
                other = shipped[resolved]
                other_name = other.get("name") or resolved.rsplit("node_modules/", 1)[-1]
                other_scope, _, other_bare = other_name.rpartition("/")
                other_purl = (f"pkg:npm/{purl_quote(other_scope)}/{purl_quote(other_bare)}@{purl_quote(other['version'])}"
                              if other_scope else f"pkg:npm/{purl_quote(other_bare)}@{purl_quote(other['version'])}")
                component.dependencies.append(other_purl)
        components.append(component)
    return components


# Renderer --------------------------------------------------------------------------------------

def verify_renderer(policy: ReleasePolicy, renderer_dir: Path = RENDERER_DIR) -> list[str]:
    """Violations of the vendored renderer: manifest, pins, file hashes, extra files, licence files."""
    errors: list[str] = []
    try:
        manifest = json.loads((renderer_dir / "manifest.json").read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        return [f"renderer manifest is unreadable: {error}"]
    pins = {entry["name"]: entry["version"] for entry in policy.raw.get("renderer-component", []) if entry.get("version")}
    manifest_versions = manifest.get("versions", {})
    for name, version in pins.items():
        if name in manifest_versions and manifest_versions[name] != version:
            errors.append(f"renderer manifest pins {name} {manifest_versions[name]}, the audited pin is {version}")
    for name in manifest_versions:
        if name not in pins:
            errors.append(f"renderer manifest lists {name}, which has no [[renderer-component]] pin in the policy")
    resources = manifest.get("resources", {})
    if not resources:
        errors.append("renderer manifest has no resources")
    for relative, expected in sorted(resources.items()):
        path = renderer_dir / relative
        if not path.is_file():
            errors.append(f"missing renderer resource: {relative}")
        elif sha256_hex(path.read_bytes()) != expected:
            errors.append(f"renderer SHA-256 mismatch for {relative}: expected {expected}, got {sha256_hex(path.read_bytes())}")
    vendor = renderer_dir / "vendor"
    if vendor.is_dir():
        listed = {Path(relative).as_posix() for relative in resources}
        for path in sorted(item for item in vendor.rglob("*") if item.is_file()):
            relative = path.relative_to(renderer_dir).as_posix()
            if relative not in listed:
                errors.append(f"renderer file {relative} is not in the manifest")
    keys = set(manifest.get("licenses", {}))
    used: set[str] = set()
    for entry in policy.raw.get("renderer-component", []):
        for key in entry["license-keys"]:
            used.add(key)
            if key not in keys:
                errors.append(f"renderer component {entry['name']}: the manifest has no licence entry {key!r}")
    for key in sorted(keys - used):
        errors.append(f"renderer manifest licence entry {key!r} belongs to no [[renderer-component]]")
    for value in manifest.get("licenses", {}).values():
        for relative in value if isinstance(value, list) else [value]:
            if not (renderer_dir / relative).is_file():
                errors.append(f"missing renderer license notice: {relative}")
    return errors


def desktop_vendor_components(policy: ReleasePolicy, repo_root: Path = REPO_ROOT) -> list[Component]:
    """Check desktop vendor sources, bundles and legal notices against their reviewed hashes."""
    components: list[Component] = []
    for entry in policy.raw.get("desktop-vendor", []):
        if not gate.spdx_satisfied(entry["license"], policy.gate.shipped):
            raise InventoryError(f"{entry['name']}: desktop vendor licence is outside the shipped allowlist")
        hashes = entry["sha256"]
        artifact, notice = entry["artifact"], entry["license-file"]
        if artifact not in hashes or notice not in hashes:
            raise InventoryError(f"{entry['name']}: the bundle and notice must both have reviewed hashes")
        for relative, expected in hashes.items():
            path = repo_root / relative
            if not path.is_file() or sha256_hex(path.read_bytes()) != expected:
                raise InventoryError(f"desktop vendor file missing or SHA-256 mismatch: {relative}")
        components.append(Component(
            "desktop-vendor", entry["name"], entry["version"], entry["license"],
            purl=entry["purl"], source=artifact, repository=entry["repository"],
            checksum=("SHA-256", hashes[artifact]),
            texts=[(Path(notice).name, normalize_text((repo_root / notice).read_bytes(), notice))],
            provenance="licence notice from the reviewed upstream source",
        ))
    return components


def renderer_components(policy: ReleasePolicy, renderer_dir: Path = RENDERER_DIR) -> list[Component]:
    manifest = json.loads((renderer_dir / "manifest.json").read_text(encoding="utf-8"))
    components: list[Component] = []
    for entry in policy.raw.get("renderer-component", []):
        files: list[str] = []
        for key in entry["license-keys"]:
            value = manifest["licenses"][key]
            files += value if isinstance(value, list) else [value]
        version = entry.get("version", "")
        component = Component(
            "renderer", entry["name"], version, entry["license"],
            purl=f"pkg:npm/{purl_quote(entry['name'])}" + (f"@{purl_quote(version)}" if version else ""),
            source="vendor/renderer (audited, vendored)",
            texts=[(Path(file).name, normalize_text((renderer_dir / file).read_bytes(), file)) for file in files],
            provenance="vendored licence notice files",
        )
        if entry.get("note"):
            component.notes.append(entry["note"])
        if not version:
            component.notes.append("The vendored manifest does not record this component's version.")
        # The bundled files are pinned by hash in the manifest; the bundle itself is one component set.
        components.append(component)
    return components


# CEF and system runtimes -----------------------------------------------------------------------

def binary_distributions(policy: ReleasePolicy, target: str, cef_dir: Path | None, skip_texts: bool,
                         model: Model) -> list[Component]:
    components: list[Component] = []
    for entry in policy.raw.get("binary-distribution", []):
        if target not in entry["targets"]:
            continue
        record_path = REPO_ROOT / entry["record"]
        record = json.loads(record_path.read_text(encoding="utf-8"))
        if record["cef_version"] != entry["version"]:
            raise InventoryError(f"{entry['record']} pins CEF {record['cef_version']}, the policy records {entry['version']}")
        archive = record["archives"].get(target)
        if archive is None:
            raise InventoryError(f"{entry['record']} has no archive for {target}")
        version = entry["version"]
        component = Component(
            "binary-distribution", entry["name"], version, entry["license"],
            purl=f"pkg:generic/chromium-embedded-framework@{purl_quote(version)}",
            source=entry["source"], description="Chromium Embedded Framework distribution bundled with the application",
            checksum=("SHA-256", archive["sha256"]), provenance="CEF distribution notice files",
        )
        if entry.get("note"):
            component.notes.append(entry["note"])
        component.properties["peerspec:archive"] = archive["name"]
        component.properties["peerspec:chromium-version"] = record["chromium_version"]
        directory = cef_dir
        if directory is None and not skip_texts:
            tools = load_sibling("cef_fetch", "cef_fetch.py", REPO_ROOT / "tools" / "cef-fetch")
            directory = tools.versioned_location(record, tools.DEFAULT_OUT) / archive["directory"]
        if skip_texts:
            model.complete = False
            model.incomplete_reasons.append("CEF LICENSE.txt and CREDITS.html were not embedded (--skip-cef-texts)")
            component.notes.append("NOT FOR RELEASE: generated with --skip-cef-texts; CEF's LICENSE.txt and CREDITS.html are not included.")
        else:
            for name in entry["notice-files"]:
                path = directory / name
                if not path.is_file():
                    raise InventoryError(
                        f"CEF notice file {path} is missing. Prepare the pinned CEF tree "
                        "(python tools/cef-fetch/cef_fetch.py prepare), pass --cef-dir, or pass --skip-cef-texts for a non-release check."
                    )
                if name.lower().endswith(".html"):
                    model.cef_notice_files[name] = path.read_bytes()
                    component.notes.append(f"{name}: Chromium's third-party credits; shipped beside this file as cef/{name}.")
                else:
                    component.texts.append((name, normalize_text(path.read_bytes(), str(path))))
        components.append(component)
    return components


def system_runtimes(policy: ReleasePolicy, os_name: str) -> list[Component]:
    components: list[Component] = []
    for entry in policy.raw.get("system-runtime", []):
        if entry["os"] != os_name:
            continue
        component = Component(
            "system-runtime", entry["name"], "", entry["license"], source=entry["source"],
            description=("Required" if entry["required"] else "Not required (listed so that bundling it fails the gate)")
            + f"; provided by the operating system ({entry['package']}); PeerSpec does not bundle it.",
        )
        component.properties["peerspec:required"] = str(entry["required"]).lower()
        component.properties["peerspec:package"] = entry["package"]
        components.append(component)
    return components


# Model assembly --------------------------------------------------------------------------------

def build_model(policy: ReleasePolicy, target: str, cargo: str, cargo_home: Path, node_modules: Path,
                cef_dir: Path | None, skip_cef_texts: bool, metadata: dict | None = None,
                tree: str | None = None, repo_root: Path = REPO_ROOT) -> Model:
    release = policy.release_target(target)
    try:
        product_license = (repo_root / PRODUCT_LICENSE_FILE).read_bytes()
        product_license.decode("utf-8")
    except (OSError, UnicodeDecodeError) as error:
        raise InventoryError(f"cannot read product {PRODUCT_LICENSE_FILE}: {error}") from error
    if not product_license.strip():
        raise InventoryError(f"product {PRODUCT_LICENSE_FILE} is empty")
    errors = verify_renderer(policy, repo_root / "vendor" / "renderer")
    if errors:
        raise InventoryError("renderer verification failed:\n  " + "\n  ".join(errors))
    lock_path = repo_root / "Cargo.lock"
    if metadata is None:
        metadata = cargo_metadata(cargo, repo_root / "Cargo.toml")
    if tree is None:
        tree = cargo_tree(cargo, repo_root / "Cargo.toml", target, release["shipped-crates"])
    workspace, registry, build_only, rust_errors = rust_components(
        metadata, tree, lock_path, release["shipped-crates"], cargo_home, policy)
    if rust_errors:
        raise InventoryError("Rust inventory failed:\n  " + "\n  ".join(rust_errors))
    packages = {package["name"]: package for package in metadata["packages"] if package["id"] in metadata["workspace_members"]}
    model = Model(
        target=target, product=release["product"], version=packages[release["shipped-crates"][0]]["version"],
        lock_sha256=sha256_hex(lock_path.read_bytes()), product_license=product_license,
        workspace=workspace, rust=registry, not_shipped_crates=build_only,
    )
    if release["npm"]:
        cpu = target.split("-", 1)[0]
        model.npm = npm_components(repo_root / "desktop" / "package-lock.json", node_modules, release["os"], cpu)
        model.desktop_vendor = desktop_vendor_components(policy, repo_root)
    model.renderer = renderer_components(policy, repo_root / "vendor" / "renderer")
    model.binary_distributions = binary_distributions(policy, target, cef_dir, skip_cef_texts, model)
    model.system_runtimes = system_runtimes(policy, release["os"])
    first_party = {cargo_purl(packages[name]["name"], packages[name]["version"]) for name in release["shipped-crates"]}
    model.root_dependencies = sorted(first_party)
    return model


# Outputs ---------------------------------------------------------------------------------------

def package_block(component: Component, store: dict[str, str]) -> list[str]:
    lines = [f"===== BEGIN PACKAGE {component.name} {component.version} ====="]
    lines.append(f"License expression: {component.license}")
    if component.source:
        lines.append(f"Source: {component.source}")
    if "peerspec:crate-url" in component.properties:
        lines.append(f"Source URL: {component.properties['peerspec:crate-url']}")
    if component.repository:
        lines.append(f"Repository: {component.repository}")
    if component.description:
        lines.append(f"Description: {component.description}")
    if component.checksum:
        lines.append(f"Checksum ({component.checksum[0]}): {component.checksum[1]}")
    if component.provenance:
        lines.append(f"License provenance: {component.provenance}")
    for note in component.notes:
        lines.append(f"Note: {note}")
    for name, text in component.texts:
        digest = sha256_hex(text)
        store.setdefault(digest, text)
        lines.append(f"License file: {name} (text sha256={digest})")
    if component.readme is not None:
        digest = sha256_hex(component.readme[1])
        store.setdefault(digest, component.readme[1])
        lines.append(f"Package README: {component.readme[0]} (text sha256={digest})")
    lines.append(f"===== END PACKAGE {component.name} {component.version} =====")
    lines.append("")
    return lines


def render_texts(store: dict[str, str]) -> list[str]:
    lines = ["#" * 8 + " Texts " + "#" * 8,
             "# Each text is printed once; packages refer to it by SHA-256 of the text below.", ""]
    for digest in sorted(store):
        lines.append(f"----- BEGIN TEXT sha256={digest} -----")
        lines.extend(store[digest].rstrip("\n").split("\n"))
        lines.append(f"----- END TEXT sha256={digest} -----")
        lines.append("")
    return lines


def header(model: Model, scope: str) -> list[str]:
    lines = [
        f"# {PRODUCT} third-party notices ({scope})",
        f"# Target: {model.target}; product: {model.product} {model.version}",
        f"# Application lock SHA-256: {model.lock_sha256}",
        "# Generated by scripts/release-inventory.py from the shipped package set of this target.",
        "# Build-only components (build scripts, download tools, generators, test tools) are not listed.",
    ]
    if not model.complete:
        lines.append("# INCOMPLETE, NOT FOR RELEASE: " + "; ".join(model.incomplete_reasons))
    return lines + [""]


def render_rust_notices(model: Model) -> str:
    store: dict[str, str] = {}
    lines = header(model, "Rust crates") + [f"# Registry packages: {len(model.rust)}", ""]
    for component in model.rust:
        lines += package_block(component, store)
    return "\n".join(lines + render_texts(store)) + "\n"


def render_notices(model: Model) -> str:
    store: dict[str, str] = {}
    lines = header(model, "all components")
    lines += [
        f"# Rust registry packages: {len(model.rust)}; npm packages: {len(model.npm)}; "
        f"desktop vendor components: {len(model.desktop_vendor)}; renderer components: {len(model.renderer)}; "
        f"binary distributions: {len(model.binary_distributions)}; "
        f"system runtimes: {len(model.system_runtimes)}",
        "",
    ]

    def section(title: str, components: list[Component]) -> None:
        nonlocal lines
        lines += ["#" * 8 + f" {title} " + "#" * 8, ""]
        for component in components:
            lines += package_block(component, store)

    section("Rust crates (crates.io)", model.rust)
    if model.npm:
        section("npm packages (desktop interface, production dependencies)", model.npm)
    if model.desktop_vendor:
        section("Vendored desktop libraries", model.desktop_vendor)
    section("Vendored renderer", model.renderer)
    if model.binary_distributions:
        section("Bundled binary distributions", model.binary_distributions)
    lines += ["#" * 8 + " System runtimes (external, not bundled) " + "#" * 8,
              "# The operating system provides these. PeerSpec does not ship them; they are listed for the legal review.", ""]
    for component in model.system_runtimes:
        lines += [f"== {component.name} ==", f"License: {component.license}", f"Source: {component.source}",
                  f"Package: {component.properties['peerspec:package']}", component.description, ""]
    return "\n".join(lines + render_texts(store)) + "\n"


def cyclonedx_license(value: str) -> dict:
    """An SPDX expression when the text parses as one, otherwise a free-text licence name."""
    if value == PRODUCT_LICENSE_ID:
        return {"license": {"name": value}}
    try:
        gate.spdx_satisfied(value, frozenset())
    except ValueError:
        return {"license": {"name": value}}
    return {"expression": value}


def cyclonedx_component(component: Component) -> dict:
    kind = {"system-runtime": "platform", "binary-distribution": "framework", "renderer": "library"}.get(component.ecosystem, "library")
    entry: dict = {"type": kind, "bom-ref": component.ref, "name": component.name}
    if component.version:
        entry["version"] = component.version
    if component.purl:
        entry["purl"] = component.purl
    entry["licenses"] = [cyclonedx_license(component.license)]
    if component.description:
        entry["description"] = component.description
    if component.checksum:
        entry["hashes"] = [{"alg": component.checksum[0], "content": component.checksum[1]}]
    references = []
    if component.repository:
        references.append({"type": "vcs", "url": component.repository})
    if component.properties.get("peerspec:crate-url"):
        references.append({"type": "distribution", "url": component.properties["peerspec:crate-url"]})
    if references:
        entry["externalReferences"] = references
    properties = {"peerspec:class": {"system-runtime": "system-runtime", "binary-distribution": "shipped (binary distribution)"}.get(component.ecosystem, "shipped")}
    if component.ecosystem == "system-runtime":
        properties["peerspec:bundled"] = "false"
        properties["peerspec:distribution"] = "external"
        entry["scope"] = "required" if component.properties["peerspec:required"] == "true" else "optional"
    else:
        entry["scope"] = "required"
    properties.update({key: value for key, value in component.properties.items() if key != "peerspec:crate-url"})
    entry["properties"] = [{"name": key, "value": value} for key, value in sorted(properties.items())]
    return entry


def render_sbom(model: Model, timestamp: str) -> dict:
    root_ref = f"pkg:generic/peer-spec@{purl_quote(model.version)}?target={model.target}"
    everything = model.workspace + model.rust + model.npm + model.desktop_vendor + model.renderer + model.binary_distributions + model.system_runtimes
    components = [cyclonedx_component(component) for component in everything]
    # The application depends on its first-party crates, the npm packages no other shipped npm
    # package depends on (the interface's direct dependencies), the renderer, CEF and the system runtimes.
    depended = {ref for component in everything for ref in component.dependencies}
    top_level = sorted(
        {component.ref for component in model.npm if component.ref not in depended}
        | {component.ref for component in model.desktop_vendor}
        | {component.ref for component in model.renderer}
        | {component.ref for component in model.binary_distributions}
        | {component.ref for component in model.system_runtimes}
        | set(model.root_dependencies)
    )
    dependencies = [{"ref": root_ref, "dependsOn": top_level}]
    for component in everything:
        if component.dependencies or component.ecosystem in ("cargo", "npm"):
            dependencies.append({"ref": component.ref, "dependsOn": sorted(set(component.dependencies))})
    properties = [{"name": "peerspec:target", "value": model.target},
                  {"name": "peerspec:lock-sha256", "value": model.lock_sha256},
                  {"name": "peerspec:notices-complete", "value": str(model.complete).lower()}]
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": "urn:uuid:" + str(uuid.uuid5(uuid.NAMESPACE_URL, f"peer-spec/{model.target}/{model.version}/{model.lock_sha256}")),
        "version": 1,
        "metadata": {
            "timestamp": timestamp,
            "tools": {"components": [{"type": "application", "name": "release-inventory.py", "group": "peer-spec"}]},
            "component": {"type": "application", "bom-ref": root_ref, "name": PRODUCT, "version": model.version,
                          "licenses": [{"license": {"name": PRODUCT_LICENSE_ID, "text": {
                              "contentType": "text/plain", "content": model.product_license.decode("utf-8"),
                          }}}],
                          "properties": properties},
        },
        "components": components,
        "dependencies": dependencies,
    }


def inventory_document(model: Model) -> dict:
    def describe(component: Component) -> dict:
        return {
            "name": component.name, "version": component.version, "license": component.license,
            "purl": component.purl, "source": component.source,
            "checksum": {"algorithm": component.checksum[0], "value": component.checksum[1]} if component.checksum else None,
            "licenseProvenance": component.provenance,
            "licenseFiles": [{"name": name, "sha256": sha256_hex(text)} for name, text in component.texts],
        }
    return {
        "target": model.target, "product": model.product, "version": model.version, "lockSha256": model.lock_sha256,
        "productLicense": {"id": PRODUCT_LICENSE_ID, "file": PRODUCT_LICENSE_FILE,
                           "sha256": sha256_hex(model.product_license)},
        "noticesComplete": model.complete, "incompleteReasons": model.incomplete_reasons,
        "counts": {"firstPartyCrates": len(model.workspace), "rustPackages": len(model.rust), "npmPackages": len(model.npm),
                   "desktopVendorComponents": len(model.desktop_vendor),
                   "rendererComponents": len(model.renderer), "binaryDistributions": len(model.binary_distributions),
                   "systemRuntimes": len(model.system_runtimes), "notShippedCrates": len(model.not_shipped_crates)},
        "firstPartyCrates": [f"{component.name} {component.version}" for component in model.workspace],
        "rust": [describe(component) for component in model.rust],
        "npm": [describe(component) for component in model.npm],
        "desktopVendor": [describe(component) for component in model.desktop_vendor],
        "renderer": [describe(component) for component in model.renderer],
        "binaryDistributions": [describe(component) for component in model.binary_distributions],
        "systemRuntimes": [{"name": component.name, "license": component.license, "source": component.source,
                            "required": component.properties["peerspec:required"] == "true",
                            "package": component.properties["peerspec:package"]} for component in model.system_runtimes],
        "notShippedCrates": model.not_shipped_crates,
    }


def inventory_tsv(model: Model) -> str:
    rows = ["name\tversion\tlicense\tsource\tlicense provenance"]
    rows += [f"{c.name}\t{c.version}\t{c.license}\t{c.source}\t{c.provenance}" for c in model.rust]
    return "\n".join(rows) + "\n"


def write_text(path: Path, text: str | bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(text, bytes):
        path.write_bytes(text)
    else:
        path.write_text(text, encoding="utf-8", newline="\n")


def write_outputs(model: Model, out: Path, what: set[str]) -> list[Path]:
    written: list[Path] = []

    def emit(name: str, content: str | bytes) -> None:
        write_text(out / name, content)
        written.append(out / name)

    if "inventory" in what:
        emit("inventory.json", json.dumps(inventory_document(model), indent=2) + "\n")
        emit("rust-license-inventory.tsv", inventory_tsv(model))
    if "notices" in what:
        emit(PRODUCT_LICENSE_FILE, model.product_license)
        emit("THIRD_PARTY_NOTICES.txt", render_notices(model))
        emit("RUST_NOTICES.txt", render_rust_notices(model))
        for name, content in model.cef_notice_files.items():
            emit(f"cef/{name}", content)
    if "sbom" in what:
        epoch = os.environ.get("SOURCE_DATE_EPOCH")
        moment = datetime.datetime.fromtimestamp(int(epoch), datetime.UTC) if epoch else datetime.datetime.now(datetime.UTC)
        emit("sbom.cdx.json", json.dumps(render_sbom(model, moment.strftime("%Y-%m-%dT%H:%M:%SZ")), indent=2) + "\n")
    return written


def summary(model: Model) -> str:
    return (f"{model.target}: {len(model.rust)} Rust packages (+{len(model.workspace)} first-party), {len(model.npm)} npm, "
            f"{len(model.desktop_vendor)} desktop vendor, {len(model.renderer)} renderer, {len(model.binary_distributions)} binary distribution(s), "
            f"{len(model.system_runtimes)} system runtime(s) external; {len(model.not_shipped_crates)} crates resolved but not shipped"
            + ("" if model.complete else "; INCOMPLETE (not for release)"))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--policy", type=Path, default=POLICY_PATH)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("verify-renderer")
    for name in ("inventory", "notices", "sbom", "all"):
        command = commands.add_parser(name)
        command.add_argument("--target", required=True)
        command.add_argument("--out", type=Path, default=None, help="default: .build/release/<target>")
        command.add_argument("--cargo", default=os.environ.get("CARGO", "cargo"))
        command.add_argument("--cargo-home", type=Path, default=Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")))
        command.add_argument("--node-modules", type=Path, default=NPM_PROJECT / "node_modules")
        command.add_argument("--cef-dir", type=Path, default=None, help="prepared CEF tree with LICENSE.txt and CREDITS.html")
        command.add_argument("--skip-cef-texts", action="store_true",
                             help="do not embed CEF's notice files; marks the output not for release")
    args = parser.parse_args()
    try:
        policy = ReleasePolicy.load(args.policy)
        if args.command == "verify-renderer":
            errors = verify_renderer(policy)
            if errors:
                for error in errors:
                    print(error, file=sys.stderr)
                return 1
            versions = ", ".join(f"{e['name']} {e['version']}" for e in policy.raw["renderer-component"] if e.get("version"))
            print(f"Renderer resources verified: {versions}.")
            return 0
        model = build_model(policy, args.target, args.cargo, args.cargo_home.expanduser().resolve(),
                            args.node_modules, args.cef_dir, args.skip_cef_texts)
    except InventoryError as error:
        print(error, file=sys.stderr)
        return 1
    what = {"inventory", "notices", "sbom"} if args.command == "all" else {args.command}
    out = (args.out or OUTPUT_ROOT / args.target).resolve()
    for path in write_outputs(model, out, what):
        print(f"wrote {path}")
    print(summary(model))
    return 0


if __name__ == "__main__":
    sys.exit(main())
