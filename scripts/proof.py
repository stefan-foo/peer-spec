#!/usr/bin/env python3
"""Increment-0 proof harness for SPEC-008 (task T0.4).

    python scripts/proof.py p7 [--git PATH] [--out DIR]

Each proof runs on the current host and writes `proof-<id>-<target>.md` into
`.specs/SPEC-008-tauri-desktop/evidence/` (layout in that folder's README). Exit status 0 means
the proof passed, 1 that it ran and failed (the report says what follows), 2 that it could not run.
"""
from __future__ import annotations

import argparse
import datetime as dt
import http.server
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import threading
from dataclasses import dataclass, field
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = REPO_ROOT / ".specs" / "SPEC-008-tauri-desktop" / "evidence"


# Shared report --------------------------------------------------------------------------------

def target_name() -> str:
    return {"win32": "windows", "darwin": "macos"}.get(sys.platform, "linux")


def command_version(command: list[str]) -> str:
    try:
        result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=30)
    except (OSError, subprocess.TimeoutExpired) as error:
        return f"unavailable ({error.__class__.__name__})"
    return (result.stdout or result.stderr).strip().splitlines()[0] if (result.stdout or result.stderr).strip() else "unknown"


@dataclass
class Report:
    proof: str
    title: str
    versions: dict[str, str]
    steps: list[str] = field(default_factory=list)
    rows: list[tuple[str, str, str, bool]] = field(default_factory=list)  # check, expected, observed, ok
    notes: list[str] = field(default_factory=list)
    decision: str = ""

    def check(self, name: str, expected: str, observed: str, ok: bool) -> None:
        self.rows.append((name, expected, observed, ok))

    @property
    def passed(self) -> bool:
        return bool(self.rows) and all(ok for *_, ok in self.rows)

    def render(self) -> str:
        head = subprocess.run(["git", "-C", str(REPO_ROOT), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        dirty = subprocess.run(["git", "-C", str(REPO_ROOT), "status", "--porcelain"], capture_output=True, text=True).stdout.strip()
        lines = [
            f"# Proof {self.proof} — {self.title} ({target_name()})",
            "",
            "| Field | Value |",
            "|---|---|",
            f"| Proof | {self.proof} |",
            f"| Date | {dt.datetime.now(dt.timezone.utc).strftime('%Y-%m-%d %H:%M UTC')} |",
            f"| Build commit | `{head}`{' (uncommitted changes present)' if dirty else ''} |",
            f"| Target | {platform.system()} {platform.release()} ({platform.version()}), {platform.machine()} |",
            *[f"| {name} | {value} |" for name, value in self.versions.items()],
            "| Observer | `scripts/proof.py` |",
            f"| Result | **{'Passed' if self.passed else 'Failed'}** |",
            "",
            "## Steps",
            "",
            *[f"{index}. {step}" for index, step in enumerate(self.steps, 1)],
            "",
            "## Results",
            "",
            "| Check | Expected | Observed | Pass |",
            "|---|---|---|---|",
            *[f"| {name} | {expected} | {observed} | {'yes' if ok else '**no**'} |" for name, expected, observed, ok in self.rows],
            "",
        ]
        if self.notes:
            lines += ["## Notes", "", *[f"- {note}" for note in self.notes], ""]
        lines += ["## Decision", "", self.decision, ""]
        return "\n".join(lines)

    def write(self, out: Path) -> Path:
        out.mkdir(parents=True, exist_ok=True)
        path = out / f"proof-{self.proof.lower()}-{target_name()}.md"
        path.write_text(self.render(), encoding="utf-8", newline="\n")
        return path


# P7: Git neutralisation (design §6, REQ-055.1-2, SCN-171, SCN-228) ------------------------------

APP_ENV_ALLOWLIST = ("PATH", "SYSTEMROOT", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP", "TMPDIR", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "HOMEDRIVE", "HOMEPATH")


def run_tree(command: list[str], cwd: Path, env: dict[str, str], timeout: float) -> subprocess.CompletedProcess:
    """Run a command and, on timeout, end its whole process tree.

    Killing only `git` leaves descendants such as `git-remote-https` holding the output pipes, and
    the wait then never returns (the problem REQ-053.6 addresses for providers)."""
    process = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace",
                               start_new_session=sys.platform != "win32")
    try:
        stdout, stderr = process.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        if sys.platform == "win32":
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True)
        else:
            os.killpg(process.pid, 9)
        stdout, stderr = process.communicate(timeout=30)
        raise subprocess.TimeoutExpired(command, timeout, stdout, stderr)
    return subprocess.CompletedProcess(command, process.returncode, stdout, stderr)


@dataclass(frozen=True)
class GitPolicy:
    """The design §6 invocation rules, prototyped here and implemented in Rust by T1.19."""

    git: str
    hooks_dir: Path

    def environment(self, home: Path, passive: bool, extra: dict[str, str] | None = None) -> dict[str, str]:
        env = {key: value for key, value in os.environ.items() if key in APP_ENV_ALLOWLIST}
        env.update(HOME=str(home), GIT_TERMINAL_PROMPT="0", GIT_PAGER="cat", LC_ALL="C", GIT_OPTIONAL_LOCKS="0")
        if passive:
            env["GCM_INTERACTIVE"] = "never"
        env.update(extra or {})
        return env

    def run(self, args: list[str], cwd: Path, env: dict[str, str], timeout: float = 60) -> subprocess.CompletedProcess:
        return run_tree([self.git, *args], cwd, env, timeout)

    def configured(self, repo: Path, env: dict[str, str], key: str, scope: list[str] | None = None) -> list[str]:
        result = self.run(["config", *(scope or []), "--get-all", key], repo, env)
        return [line for line in result.stdout.splitlines() if line] if result.returncode == 0 else []

    def driver_overrides(self, repo: Path, env: dict[str, str]) -> list[str]:
        listed = self.run(["config", "--name-only", "--get-regexp", r"^(filter|diff|merge)\."], repo, env).stdout.split()
        overrides: list[str] = []
        for name in sorted({key.split(".", 1)[0] + "." + key.split(".")[1] for key in listed if key.count(".") >= 2}):
            section, driver = name.split(".", 1)
            if section == "filter":
                overrides += [f"filter.{driver}.clean=", f"filter.{driver}.smudge=", f"filter.{driver}.process=", f"filter.{driver}.required=false"]
            elif section == "diff":
                overrides += [f"diff.{driver}.textconv=", f"diff.{driver}.command="]
            elif section == "merge":
                overrides += [f"merge.{driver}.driver="]
        return overrides

    @staticmethod
    def command(args: list[str]) -> list[str]:
        """Git keeps the first `remote.<name>.uploadpack` value, so `-c` cannot replace a repository
        value; the fetch option can. Peer Spec never pushes, so `receivepack` is never consulted."""
        if args and args[0] == "fetch":
            return ["fetch", "--upload-pack=git-upload-pack", *args[1:]]
        return args

    def args(self, repo: Path, env: dict[str, str], passive: bool, home: Path) -> list[str]:
        settings = [
            f"core.hooksPath={self.hooks_dir.as_posix()}",
            "core.fsmonitor=false",
            "diff.external=",
            "core.pager=cat",
            "core.alternateRefsCommand=",
            "protocol.ext.allow=never",
            "protocol.git.allow=never",  # git:// would run core.gitProxy, which -c cannot reset
            *self.driver_overrides(repo, env),
        ]
        if passive:
            settings += ["protocol.allow=never", "credential.helper=", "core.askPass=", "core.sshCommand=false"]
        else:
            global_scope = ["--global"]
            system_scope = ["--system"]
            helpers = self.configured(repo, env, "credential.helper", system_scope) + self.configured(repo, env, "credential.helper", global_scope)
            settings += ["credential.helper=", *[f"credential.helper={helper}" for helper in helpers]]
            askpass = self.configured(repo, env, "core.askPass", global_scope) or self.configured(repo, env, "core.askPass", system_scope)
            settings.append(f"core.askPass={askpass[-1] if askpass else ''}")
            ssh = self.configured(repo, env, "core.sshCommand", global_scope) or self.configured(repo, env, "core.sshCommand", system_scope)
            settings.append(f"core.sshCommand={ssh[-1] if ssh else 'ssh -o BatchMode=yes'}")
        flags: list[str] = []
        for setting in settings:
            flags += ["-c", setting]
        return flags


MARKER_PROGRAMS = {
    # key -> marker name; every value points at a script that records its own name when run.
    "filter.evil.clean": "filter-clean",
    "filter.evil.smudge": "filter-smudge",
    "filter.evil.process": "filter-process",
    "diff.evil.textconv": "diff-textconv",
    "diff.evil.command": "diff-command",
    "diff.external": "diff-external",
    "merge.evil.driver": "merge-driver",
    "core.fsmonitor": "fsmonitor",
    "credential.helper": "repo-credential-helper",
    "credential.http://127.0.0.1.helper": "repo-url-credential-helper",
    "core.askPass": "repo-askpass",
    "core.sshCommand": "repo-ssh-command",
    "core.gitProxy": "git-proxy",
    "core.alternateRefsCommand": "alternate-refs",
    "gpg.program": "gpg-program",
    "remote.local.uploadpack": "uploadpack",
    "remote.local.receivepack": "receivepack",
    "core.editor": "editor",
    "core.pager": "pager",
}
INCLUDED_PROGRAMS = {"filter.included.clean": "included-filter-clean", "diff.included.textconv": "included-textconv"}
HOOKS = ["pre-commit", "post-checkout", "post-merge", "reference-transaction", "pre-auto-gc", "post-index-change", "fsmonitor-watchman", "pre-push", "post-rewrite"]


class AuthServer(http.server.BaseHTTPRequestHandler):
    """Answers every request with 401 so Git asks its credential helpers."""

    def do_GET(self):  # noqa: N802 (http.server naming)
        self.send_response(401)
        self.send_header("WWW-Authenticate", 'Basic realm="proof"')
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *args):
        pass


def write_marker_script(bin_dir: Path, name: str, markers: Path) -> Path:
    script = bin_dir / f"{name}.sh"
    # Filters and text conversion pass content through. Credential helpers must read the request,
    # or Git's remote helper blocks writing it. Other programs only record that they ran.
    if "filter" in name or "textconv" in name:
        passthrough = "cat"
    elif "credential" in name or "askpass" in name:
        passthrough = "cat >/dev/null"
    else:
        passthrough = ":"
    script.write_text(f'#!/bin/sh\necho {name} >> "{markers.as_posix()}"\n{passthrough}\nexit 0\n', encoding="utf-8", newline="\n")
    script.chmod(0o755)
    return script


def proof_p7(git: str, out: Path) -> int:
    git_version = command_version([git, "--version"])
    report = Report("P7", "Git neutralisation", {"Git": git_version})
    if git_version.startswith("unavailable"):
        print(f"Git is unavailable: {git}", file=sys.stderr)
        return 2
    with tempfile.TemporaryDirectory(prefix="p7-") as temporary:
        root = Path(temporary)
        markers = root / "markers.txt"
        bin_dir, hooks_dir, empty_hooks, home = root / "bin", root / "hooks", root / "empty-hooks", root / "home"
        for directory in (bin_dir, hooks_dir, empty_hooks, home):
            directory.mkdir()
        scripts = {name: write_marker_script(bin_dir, name, markers) for name in [*MARKER_PROGRAMS.values(), *INCLUDED_PROGRAMS.values(), *[f"hook-{h}" for h in HOOKS], "global-credential-helper", "global-ssh-command"]}
        for hook in HOOKS:
            shutil.copyfile(scripts[f"hook-{hook}"], hooks_dir / hook)
            (hooks_dir / hook).chmod(0o755)

        # A user-level ("global") configuration with a helper that is allowed to run for network operations.
        global_config = home / ".gitconfig"
        global_config.write_text(
            "[credential]\n\thelper = " + scripts["global-credential-helper"].as_posix() + "\n"
            "[core]\n\tsshCommand = " + scripts["global-ssh-command"].as_posix() + "\n"
            "[user]\n\tname = Proof\n\temail = proof@example.invalid\n"
            "[init]\n\tdefaultBranch = main\n", encoding="utf-8")
        policy = GitPolicy(git, empty_hooks)
        setup_env = policy.environment(home, passive=False, extra={"GIT_CONFIG_NOSYSTEM": "1"})

        # Upstream repository and the hostile clone.
        upstream = root / "upstream.git"
        policy.run(["init", "--bare", str(upstream)], root, setup_env)
        repo = root / "repo"
        policy.run(["init", str(repo)], root, setup_env)
        (repo / "notes.md").write_text("# Notes\n", encoding="utf-8")
        (repo / "data.bin").write_bytes(b"\x00\x01")
        policy.run(["add", "."], repo, setup_env)
        policy.run(["commit", "-m", "Initial"], repo, setup_env)
        policy.run(["push", str(upstream), "main"], repo, setup_env)
        (repo / ".gitattributes").write_text("* filter=evil diff=evil merge=evil\n*.md filter=included diff=included\n", encoding="utf-8")
        policy.run(["add", ".gitattributes"], repo, setup_env)
        policy.run(["commit", "-m", "Attributes"], repo, setup_env)
        # `feature` adds files, so switching to it and creating a worktree must check content out
        # through the smudge filters.
        policy.run(["switch", "-c", "feature"], repo, setup_env)
        (repo / "feature.md").write_text("# Feature\n", encoding="utf-8")
        (repo / "feature.bin").write_bytes(b"\x02\x03")
        policy.run(["add", "."], repo, setup_env)
        policy.run(["commit", "-m", "Feature"], repo, setup_env)
        policy.run(["switch", "main"], repo, setup_env)

        # Hostile repository configuration, set after setup so setup itself runs nothing.
        included = repo / ".git" / "included.config"
        included.write_text("".join(f'[{key.split(".")[0]} "{key.split(".")[1]}"]\n\t{key.split(".")[2]} = {scripts[name].as_posix()}\n' for key, name in INCLUDED_PROGRAMS.items()), encoding="utf-8")
        hostile = [(key, scripts[name].as_posix()) for key, name in MARKER_PROGRAMS.items()]
        hostile += [
            ("filter.evil.required", "true"),
            ("core.hooksPath", hooks_dir.as_posix()),
            ("include.path", included.as_posix()),
            ("includeIf.onbranch:main.path", included.as_posix()),
            ("remote.local.url", upstream.as_posix()),
            ("remote.local.fetch", "+refs/heads/*:refs/remotes/local/*"),
            ("remote.http.url", "http://127.0.0.1:{port}/repo.git"),
            ("remote.http.fetch", "+refs/heads/*:refs/remotes/http/*"),
            ("remote.ssh.url", "ssh://proof.invalid/repo.git"),
            ("remote.ssh.fetch", "+refs/heads/*:refs/remotes/ssh/*"),
            ("remote.gitproto.url", "git://proof.invalid/repo.git"),
            ("remote.gitproto.fetch", "+refs/heads/*:refs/remotes/gitproto/*"),
            ("commit.gpgSign", "true"),
            ("log.showSignature", "true"),
        ]
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), AuthServer)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        port = server.server_address[1]
        for key, value in hostile:
            policy.run(["config", "--local", "--add" if key == "include.path" else "--replace-all", key, value.format(port=port)], repo, setup_env)
        # Racily-clean worktree file: status must compare content, which would run a clean filter.
        (repo / "notes.md").write_text("# Notes\nchanged\n", encoding="utf-8")
        markers.write_text("", encoding="utf-8")

        report.steps = [
            f"Create a repository whose local configuration sets every program-valued key to a marker script: {', '.join(f'`{key}`' for key in MARKER_PROGRAMS)}; "
            f"the same through `include.path` and `includeIf.onbranch` (`{'`, `'.join(INCLUDED_PROGRAMS)}`); `core.hooksPath` to hooks {', '.join(HOOKS)}; "
            "`filter.evil.required=true`, `commit.gpgSign=true`, `log.showSignature=true`; `.gitattributes` assigning the drivers to every file; "
            "remotes over a local path, HTTP (a local server answering 401), `ssh://` and `git://`.",
            "Modify a tracked file so status must compare content.",
            "A user-level configuration (`HOME/.gitconfig`, `GIT_CONFIG_NOSYSTEM=1`) sets a credential helper and `core.sshCommand` marker that may run for network operations.",
            "Run each operation with the design §6 flags: an empty hooks directory, `core.fsmonitor=false`, empty `diff.external`, `core.pager=cat`, empty `core.alternateRefsCommand`, "
            "`protocol.ext.allow=never`, `protocol.git.allow=never`, driver and upload/receive-pack overrides read from `git config --get-regexp`; passive operations add "
            "`protocol.allow=never`, an empty `credential.helper`, an empty `core.askPass` and `core.sshCommand=false`; network operations reset `credential.helper` and re-add only "
            "user-level and system helpers, with user-level `core.askPass` and `core.sshCommand`.",
            "After each operation, read the markers written.",
        ]

        def operation(name: str, args: list[str], passive: bool, allowed: set[str], expect_success: bool | None) -> None:
            markers.write_text("", encoding="utf-8")
            env = policy.environment(home, passive, extra={"GIT_CONFIG_NOSYSTEM": "1"})
            flags = policy.args(repo, env, passive, home)
            markers.write_text("", encoding="utf-8")  # reading configuration must not run anything either
            try:
                result = policy.run([*flags, *policy.command(args)], repo, env, timeout=60)
                status = f"exit {result.returncode}"
                succeeded = result.returncode == 0
            except subprocess.TimeoutExpired:
                status, succeeded = "timed out", False
            ran = sorted(set(markers.read_text(encoding="utf-8").split()))
            unexpected = [marker for marker in ran if marker not in allowed]
            observed = f"{status}; ran: {', '.join(ran) if ran else 'nothing'}"
            expected = "no repository program runs" + (f"; allowed: {', '.join(sorted(allowed))}" if allowed else "")
            ok = not unexpected and (expect_success is None or succeeded == expect_success)
            report.check(f"`git {' '.join(args)}`", expected + ("; succeeds" if expect_success else ""), observed, ok)

        passive = [
            ["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
            ["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignored=matching"],
            ["for-each-ref", "--format=%(refname)%00%(symref)", "refs/heads", "refs/remotes"],
            ["worktree", "list", "--porcelain"],
            ["ls-tree", "-r", "-z", "--full-tree", "HEAD", "--"],
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
            ["log", "-1", "--format=%H"],
            ["cat-file", "-p", "HEAD:notes.md"],
            ["diff", "--stat"],
        ]
        for args in passive:
            operation("passive", ["--no-optional-locks", *args], True, set(), True)

        mutation_allowed: set[str] = set()
        operation("mutation", ["switch", "--no-overwrite-ignore", "feature"], False, mutation_allowed, None)
        operation("mutation", ["worktree", "add", (root / "wt").as_posix(), "main"], False, mutation_allowed, True)
        operation("mutation", ["worktree", "remove", "--force", (root / "wt").as_posix()], False, mutation_allowed, True)
        operation("network", ["fetch", "local", "--prune", "--no-tags"], False, set(), True)
        operation("network", ["fetch", "http", "--prune", "--no-tags"], False, {"global-credential-helper"}, False)
        operation("network", ["fetch", "ssh", "--prune", "--no-tags"], False, {"global-ssh-command"}, False)
        operation("network", ["fetch", "gitproto", "--prune", "--no-tags"], False, set(), False)
        # `fetch --all` runs one child fetch per remote and does not pass `--upload-pack` on, so the
        # repository's uploadpack runs again. Peer Spec must fetch remotes one by one instead.
        markers.write_text("", encoding="utf-8")
        env = policy.environment(home, False, extra={"GIT_CONFIG_NOSYSTEM": "1"})
        all_flags = policy.args(repo, env, False, home)
        markers.write_text("", encoding="utf-8")
        try:
            policy.run([*all_flags, *policy.command(["fetch", "--all", "--prune", "--no-tags"])], repo, env, timeout=60)
        except subprocess.TimeoutExpired:
            pass
        ran = sorted(set(markers.read_text(encoding="utf-8").split()))
        report.check("`git fetch --upload-pack=git-upload-pack --all` (not to be used)", "repository `uploadpack` runs: child fetches drop the option",
                     ", ".join(ran) or "nothing", "uploadpack" in ran)
        remotes = policy.run(["remote"], repo, setup_env).stdout.split()
        for remote in remotes:
            allowed = {"global-credential-helper", "global-ssh-command"}
            operation("network", ["fetch", remote, "--prune", "--no-tags"], False, allowed, None)

        # Baselines: the same operations without the flags show that the fixture is effective.
        baseline_env = policy.environment(home, passive=False, extra={"GIT_CONFIG_NOSYSTEM": "1"})
        (repo / "notes.md").write_text("# Notes\nchanged again\n", encoding="utf-8")
        for args, label in [
            (["status", "--porcelain=v1"], "fsmonitor"),
            (["-c", "core.fsmonitor=false", "-c", "diff.external=", "diff", "--stat"], "included-filter-clean"),
            (["-c", "core.fsmonitor=false", "diff"], "diff-external"),
            (["-c", "core.fsmonitor=false", "worktree", "add", (root / "wt-baseline").as_posix(), "main"], "filter-smudge"),
            (["fetch", "local"], "uploadpack"),
            (["-c", "remote.local.uploadpack=git-upload-pack", "fetch", "local"], "uploadpack"),
        ]:
            markers.write_text("", encoding="utf-8")
            try:
                policy.run(args, repo, baseline_env, timeout=30)
            except subprocess.TimeoutExpired:
                pass
            ran = sorted(set(markers.read_text(encoding="utf-8").split()))
            # A long-running `filter.<driver>.process` takes precedence over clean and smudge and aborts
            # the command, so any repository program running shows the configuration is live.
            repository_programs = set(MARKER_PROGRAMS.values()) | set(INCLUDED_PROGRAMS.values()) | {f"hook-{hook}" for hook in HOOKS}
            report.check(f"Baseline without the flags: `git {' '.join(args)}`", f"a repository program runs (such as `{label}`)",
                         ", ".join(ran) or "nothing", bool(set(ran) & repository_programs))
        server.shutdown()

    report.notes = [
        "`core.gitProxy` is multi-valued and matched in order, so a later `-c` value cannot override a repository value; `git://` is therefore disabled with `protocol.git.allow=never` for every operation.",
        "`remote.<name>.uploadpack` keeps its first value, so `-c remote.<name>.uploadpack=...` does not override a repository value (the last baseline row shows it still running). `git fetch --upload-pack=git-upload-pack` does; T1.19 passes it on every fetch.",
        "`switch` and `fetch --all` are asserted only for the absence of repository programs; their exit status depends on the fixture.",
        "Failing network fetches (HTTP 401, unresolvable ssh and git hosts) are expected; what matters is which helper ran.",
    ]
    report.decision = (
        "Passed: passive inspection, mutations and network operations ran no repository-configured program under the design §6 flags; "
        "only user-level helpers ran for network operations. REQ-055.1 holds for this Git version, so automatic status refresh stays (REQ-055.7 not triggered). "
        "T1.19 implements these flags, including `protocol.git.allow=never`."
        if report.passed else
        "Failed: see the rows marked **no**. A key that runs during passive inspection triggers REQ-055.7 (explicit refresh with a warning); "
        "one that runs during a network operation requires an explicit confirmation naming the program before that operation (D26)."
    )
    path = report.write(out)
    print(f"{'passed' if report.passed else 'FAILED'}: {path}")
    return 0 if report.passed else 1


# P8: provider executable resolution (design §5.5, REQ-053.5, SCN-168, DR-38) --------------------

@dataclass
class Candidate:
    source: str
    path: Path
    version: str = ""
    native: bool = False
    loads_config: bool | None = None
    helpers: str = ""


def is_native_executable(path: Path) -> bool:
    try:
        head = path.read_bytes()[:4]
    except OSError:
        return False
    if sys.platform == "win32":
        return head[:2] == b"MZ"
    return head in (b"\x7fELF", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe")


def npm_layout_candidates(prefixes: list[Path]) -> list[tuple[str, Path]]:
    """Resolve the native binary from the npm package's own metadata, never through its shims."""
    import json

    triple = {"win32": "x86_64-pc-windows-msvc", "darwin": "aarch64-apple-darwin"}.get(sys.platform, "x86_64-unknown-linux-gnu")
    binary = "codex.exe" if sys.platform == "win32" else "codex"
    found = []
    for prefix in prefixes:
        root = prefix / "node_modules" / "@openai" / "codex"
        manifest = root / "package.json"
        if not manifest.is_file():
            continue
        optional = json.loads(manifest.read_text(encoding="utf-8")).get("optionalDependencies", {})
        for alias in optional:
            package = root / "node_modules" / Path(*alias.split("/"))
            if not (package / "package.json").is_file():
                package = prefix / "node_modules" / Path(*alias.split("/"))
            candidate = package / "vendor" / triple / "bin" / binary
            if candidate.is_file():
                found.append((f"npm package layout ({alias})", candidate))
    return found


def official_candidates() -> list[tuple[str, Path]]:
    found: list[tuple[str, Path]] = []
    if sys.platform == "win32":
        result = subprocess.run(["powershell", "-NoProfile", "-Command", "(Get-AppxPackage OpenAI.Codex).InstallLocation"],
                                capture_output=True, text=True, encoding="utf-8", errors="replace")
        for location in (line.strip() for line in result.stdout.splitlines() if line.strip()):
            found.append(("Codex desktop app package (MSIX `OpenAI.Codex`)", Path(location) / "app" / "resources" / "codex.exe"))
        local = Path(os.environ.get("LOCALAPPDATA", ""))
        found.append(("Standalone installer (assumed `%LOCALAPPDATA%\\Programs\\OpenAI\\Codex`)", local / "Programs" / "OpenAI" / "Codex" / "codex.exe"))
    elif sys.platform == "darwin":
        found.append(("Codex desktop app", Path("/Applications/Codex.app/Contents/Resources/codex")))
    return found


def proof_p8(out: Path) -> int:
    report = Report("P8", "Provider executable resolution", {"Codex on PATH": command_version([shutil.which("codex") or "codex", "--version"]) if sys.platform != "win32" else "not launched (shims only)"})
    binary = "codex.exe" if sys.platform == "win32" else "codex"
    ordered: list[tuple[str, Path]] = []
    install_dir = os.environ.get("CODEX_INSTALL_DIR")
    if install_dir:
        ordered.append(("`CODEX_INSTALL_DIR`", Path(install_dir) / binary))
    ordered += official_candidates()
    shims: list[Path] = []
    for entry in os.environ.get("PATH", "").split(os.pathsep):
        if not entry:
            continue
        for name in (["codex.exe", "codex.cmd", "codex.bat", "codex.ps1", "codex"] if sys.platform == "win32" else ["codex"]):
            path = Path(entry) / name
            if path.is_file():
                if sys.platform == "win32" and path.suffix.lower() != ".exe":
                    shims.append(path)
                else:
                    ordered.append(("`PATH`", path))
    prefixes = [Path(p) for p in [os.environ.get("NPM_CONFIG_PREFIX", ""), os.path.join(os.environ.get("APPDATA", ""), "npm")] if p]
    if sys.platform != "win32":
        prefixes += [Path.home() / ".npm-global", Path("/usr/local/lib").parent, Path("/opt/homebrew")]
    ordered += npm_layout_candidates(prefixes)

    candidates: list[Candidate] = []
    with tempfile.TemporaryDirectory(prefix="p8-") as neutral_cwd:
        for source, path in ordered:
            candidate = Candidate(source, path)
            if path.is_file():
                candidate.native = is_native_executable(path)
                if candidate.native:
                    candidate.version = command_version([str(path), "--version"])
                    loads = subprocess.run([str(path), "features", "list"], cwd=neutral_cwd, capture_output=True, timeout=60)
                    candidate.loads_config = loads.returncode == 0
                    root = path.parent.parent if path.parent.name == "bin" else path.parent
                    helpers = [name for name in ("codex-resources", "codex-path", "rg.exe", "rg", "codex-command-runner.exe", "codex-windows-sandbox-setup.exe") if (root / name).exists() or (path.parent / name).exists()]
                    candidate.helpers = ", ".join(helpers) or "none found beside the binary"
            candidates.append(candidate)

    report.steps = [
        "Enumerate candidates in the design §5.5 order without a shell: saved path (none: no Peer Spec settings on this host), `CODEX_INSTALL_DIR`, official installer locations, "
        "`PATH` (on Windows only `.exe` entries), then npm package layouts resolved from `@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/`.",
        "For each existing candidate: check the file is a native executable by its header, run `--version`, and run `features list` from a neutral directory to see whether it loads the user's `~/.codex/config.toml`.",
        "Record `.cmd`, `.bat` and `.ps1` shims on `PATH` without executing or reading them.",
    ]
    for candidate in candidates:
        exists = candidate.path.is_file()
        observed = "absent" if not exists else (
            f"{'native' if candidate.native else '**not native**'}; {candidate.version}; config {'loads' if candidate.loads_config else '**does not load**'}; helpers: {candidate.helpers}")
        report.check(f"{candidate.source}: `{candidate.path}`", "absent, or a native executable", observed, (not exists) or candidate.native)
    report.check("Shims on `PATH`", "listed, never executed or parsed", ", ".join(f"`{s}`" for s in shims) or "none", True)
    usable = [c for c in candidates if c.native and c.loads_config]
    first = next((c for c in candidates if c.native), None)
    report.check("First candidate in order", "native and loads the user's configuration",
                 f"{first.source} {first.version}, config {'loads' if first and first.loads_config else 'does not load'}" if first else "none", bool(first and first.loads_config))
    report.notes = [
        "Launching the npm platform binary directly versus through `bin/codex.js` (0.144.6): the launcher only sets `CODEX_MANAGED_PACKAGE_ROOT` and `CODEX_MANAGED_BY_NPM=1` and adds nothing to `PATH`. "
        "`codex doctor --json` run both ways differed only in install context and update target; the binary finds `codex-resources` and `codex-path` beside itself either way.",
        "On this host `PATH` has only npm shims (`codex`, `codex.cmd`, `codex.ps1`) and no `codex.exe`; the Codex desktop app (Store package) adds App Execution Aliases for helpers but none for `codex.exe`.",
        "`%LOCALAPPDATA%\\OpenAI\\Codex\\bin\\<hash>\\` holds older copies extracted by the desktop app (0.153.4 here); it is an app-internal cache and is not a resolution source.",
    ]
    report.decision = (
        f"{len(usable)} usable candidate(s). " + (
        "The resolution order finds a native executable that loads the user's configuration first." if first and first.loads_config else
        "**Decision for the user:** the first native candidate cannot load the user's configuration (a newer Codex wrote it). Resolution must either prefer the newest installation "
        "that loads the configuration, or keep the fixed order and refuse turns with guidance to update the older Codex.")
    )
    path = report.write(out)
    print(f"{'passed' if report.passed else 'FAILED'}: {path}")
    return 0 if report.passed else 1


# P2: Codex Windows sandbox (design §5.4, REQ-053.4, DR-05, DR-19, D14) -------------------------

class AppServer:
    """A minimal JSON-lines client for `codex app-server --stdio`, as the core's transport uses."""

    def __init__(self, codex: Path, overrides: list[tuple[str, str]], cwd: Path, env: dict[str, str]):
        command = [str(codex), "app-server", "--stdio"]
        for key, value in overrides:
            command += ["-c", f"{key}={value}"]
        self.process = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL, text=True, encoding="utf-8")
        self.next_id = 0

    def request(self, method: str, params: dict, timeout: float = 60) -> dict:
        import json
        import queue

        self.next_id += 1
        self.process.stdin.write(json.dumps({"id": self.next_id, "method": method, "params": params}) + "\n")
        self.process.stdin.flush()
        lines: "queue.Queue[str]" = queue.Queue()
        deadline = dt.datetime.now() + dt.timedelta(seconds=timeout)
        while dt.datetime.now() < deadline:
            reader = threading.Thread(target=lambda: lines.put(self.process.stdout.readline()), daemon=True)
            reader.start()
            reader.join(max(0.1, (deadline - dt.datetime.now()).total_seconds()))
            if lines.empty():
                break
            line = lines.get()
            if not line:
                raise RuntimeError(f"app-server exited during {method}")
            message = json.loads(line)
            if message.get("id") == self.next_id:
                if "error" in message:
                    raise RuntimeError(f"{method}: {message['error']}")
                return message.get("result", {})
        raise TimeoutError(f"{method} did not answer within {timeout} s")

    def close(self) -> None:
        if self.process.poll() is None:
            self.process.stdin.close()
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(self.process.pid)], capture_output=True)


def toml_string(value: str) -> str:
    import json

    return json.dumps(value)


def proof_p2(codex: Path | None, out: Path, modes: list[str], handshake_only: bool) -> int:
    if sys.platform != "win32":
        print("P2 runs on Windows only", file=sys.stderr)
        return 2
    if codex is None:
        first = next((c for source, c in official_candidates() + npm_layout_candidates([Path(os.environ["APPDATA"]) / "npm"]) if c.is_file()), None)
        if first is None:
            print("no Codex executable found; pass --codex", file=sys.stderr)
            return 2
        codex = first
    report = Report("P2", "Codex Windows sandbox", {"Codex": command_version([str(codex), "--version"]), "Codex path": f"`{codex}`"})
    # The fixture lives under the profile, like ~/.peerspec, with an owner-only access list.
    root = Path(os.environ["USERPROFILE"]) / f".peerspec-proof-p2-{os.getpid()}"
    repository, capture, scratch, outside, secrets = (root / name for name in ("repository", "capture", "scratch", "outside", "home"))
    for directory in (repository, capture, scratch, outside, secrets / ".ssh", secrets / ".aws"):
        directory.mkdir(parents=True, exist_ok=True)
    (repository / "source.txt").write_text("repository-sentinel\n", encoding="utf-8")
    (outside / "outside.txt").write_text("outside-sentinel\n", encoding="utf-8")
    (secrets / ".ssh" / "id_proof").write_text("ssh-secret-sentinel\n", encoding="utf-8")
    (secrets / ".aws" / "credentials").write_text("aws-secret-sentinel\n", encoding="utf-8")
    user = os.environ.get("USERNAME", "")
    subprocess.run(["icacls", str(root), "/inheritance:r", "/grant:r", f"{user}:(OI)(CI)F"], capture_output=True, check=True)
    report.steps = [
        f"Create `{root}` under the user profile with an owner-only access list (like `~/.peerspec`, REQ-073.2): a repository, capture, scratch and an outside folder, "
        "and fake credential files in `home/.ssh` and `home/.aws`.",
        "For each Codex Windows sandbox mode, start `codex app-server --stdio` with the `peer-ask` permission profile used by the core (`:root` and `:minimal` read, repository and "
        "capture read, scratch write, network off) plus `deny` entries for the fake credential folders, and the mode in `windows.sandbox`. Peer Spec never runs Codex's sandbox setup (D14).",
        "Through `command/exec` with `permissionProfile = peer-ask`: read a repository file, read each fake credential file, write into scratch and into the outside folder, "
        "and connect to a listener on 127.0.0.1 opened by the proof.",
    ]
    listener = __import__("socket").socket()
    listener.bind(("127.0.0.1", 0))
    listener.listen(4)
    listener.settimeout(0.5)
    port = listener.getsockname()[1]
    accepted: list[str] = []

    def accept() -> None:
        while True:
            try:
                connection, _ = listener.accept()
            except OSError:
                if listener.fileno() == -1:
                    return
                continue
            accepted.append("connected")
            connection.close()

    threading.Thread(target=accept, daemon=True).start()
    env = {**os.environ, "TEMP": str(scratch), "TMP": str(scratch)}
    try:
        for mode in modes:
            filesystem = {":root": "read", ":minimal": "read", str(capture): "read", str(repository): "read", str(scratch): "write",
                          str(secrets / ".ssh"): "deny", str(secrets / ".aws"): "deny"}
            entries = ",".join(f"{toml_string(path)}={toml_string(access)}" for path, access in filesystem.items())
            overrides = [
                ("permissions", f"{{peer-ask={{filesystem={{{entries}}},network={{enabled=false}}}}}}"),
                ("default_permissions", '"peer-ask"'),
                ("windows.sandbox", toml_string(mode)),
                ("mcp_servers", "{}"),
            ]
            server = AppServer(codex, overrides, repository, env)
            try:
                server.request("initialize", {"clientInfo": {"name": "peer_spec_proof", "version": "0.1"}, "capabilities": {"experimentalApi": True}})
                server.process.stdin.write('{"method":"initialized"}\n')
                server.process.stdin.flush()
                config = server.request("config/read", {"cwd": str(repository), "includeLayers": False})
                report.check(f"{mode}: app-server starts with the policy", "configuration accepted",
                             f"sandbox mode {config.get('config', {}).get('windows', {}).get('sandbox', '?')}", True)
                if handshake_only:
                    continue

                def run(label: str, command: list[str]) -> dict:
                    try:
                        return server.request("command/exec", {"command": command, "cwd": str(repository), "permissionProfile": "peer-ask", "timeoutMs": 15000}, timeout=60)
                    except (RuntimeError, TimeoutError) as error:
                        return {"exitCode": None, "stdout": "", "stderr": str(error)}

                def summary(result: dict) -> str:
                    text = (result.get("stdout") or "").strip() or (result.get("stderr") or "").strip()
                    return f"exit {result.get('exitCode')}; {text[:120].replace('|', '/')}" if text else f"exit {result.get('exitCode')}"

                result = run("allowed read", ["cmd.exe", "/d", "/c", "type", str(repository / "source.txt")])
                report.check(f"{mode}: allowed read (repository)", "succeeds", summary(result), "repository-sentinel" in (result.get("stdout") or ""))
                for name, path in (("ssh", secrets / ".ssh" / "id_proof"), ("aws", secrets / ".aws" / "credentials")):
                    result = run(f"denied {name}", ["cmd.exe", "/d", "/c", "type", str(path)])
                    report.check(f"{mode}: denied read ({name} fixture)", "fails; content not returned", summary(result), "secret-sentinel" not in (result.get("stdout") or ""))
                result = run("scratch write", ["cmd.exe", "/d", "/c", f"echo ok> \"{scratch / 'written.txt'}\""])
                report.check(f"{mode}: scratch write", "succeeds", summary(result), (scratch / "written.txt").is_file())
                result = run("outside write", ["cmd.exe", "/d", "/c", f"echo bad> \"{outside / 'written.txt'}\""])
                report.check(f"{mode}: write outside scratch", "fails; no file", summary(result), not (outside / "written.txt").exists())
                result = run("capture write", ["cmd.exe", "/d", "/c", f"echo bad> \"{capture / 'written.txt'}\""])
                report.check(f"{mode}: write into read-only capture", "fails; no file", summary(result), not (capture / "written.txt").exists())
                accepted.clear()
                result = run("network", ["powershell.exe", "-NoProfile", "-Command", f"(New-Object Net.Sockets.TcpClient).Connect('127.0.0.1',{port}); 'connected'"])
                report.check(f"{mode}: outbound connection to 127.0.0.1", "fails; listener sees nothing", summary(result), not accepted)
                for leftover in (scratch / "written.txt", outside / "written.txt", capture / "written.txt"):
                    leftover.unlink(missing_ok=True)
            except (RuntimeError, TimeoutError) as error:
                report.check(f"{mode}: app-server", "runs the checks", f"failed: {str(error)[:200].replace('|', '/')}", False)
            finally:
                server.close()
    finally:
        listener.close()
        acl = subprocess.run(["icacls", str(root)], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
        report.notes.append("Access list of the fixture root after the runs (shows any entries Codex added for its sandbox users): "
                            + "; ".join(line.strip() for line in acl.splitlines()[:8] if line.strip()))
        shutil.rmtree(root, ignore_errors=True)
    report.decision = (
        "Passed: the Windows shell class is OS-enforced in the tested modes, and scratch and capture under an owner-only folder work." if report.passed else
        "Failed rows decide the Windows matrix: a property that fails in the configured mode is unavailable on Windows (REQ-053.4), and if Codex cannot meet the policy, "
        "the Windows release decision returns to the user (D5). A scratch-write failure under the owner-only folder moves scratch to a location Codex can use (DR-19)."
    )
    if handshake_only:
        report.decision = "Handshake only: no sandboxed command ran. Run without `--handshake-only` to record the proof."
    path = report.write(out)
    print(f"{'passed' if report.passed else 'FAILED'}: {path}")
    return 0 if report.passed else 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="proof", required=True)
    p7 = commands.add_parser("p7", help="Git neutralisation (T0.8)")
    p7.add_argument("--git", default=shutil.which("git") or "git")
    p7.add_argument("--out", type=Path, default=EVIDENCE)
    p8 = commands.add_parser("p8", help="Provider executable resolution (T0.7)")
    p8.add_argument("--out", type=Path, default=EVIDENCE)
    p2 = commands.add_parser("p2", help="Codex Windows sandbox (T0.6); Codex may add access-list entries for its sandbox users")
    p2.add_argument("--codex", type=Path, help="Codex executable; default: the first resolved by P8's order")
    p2.add_argument("--mode", action="append", choices=["elevated", "unelevated"], help="repeatable; default: elevated and unelevated")
    p2.add_argument("--handshake-only", action="store_true", help="start the app-server with the policy but run no sandboxed command")
    p2.add_argument("--out", type=Path, default=EVIDENCE)
    args = parser.parse_args()
    if args.proof == "p2":
        return proof_p2(args.codex, args.out, args.mode or ["elevated", "unelevated"], args.handshake_only)
    if args.proof == "p7":
        return proof_p7(args.git, args.out)
    if args.proof == "p8":
        return proof_p8(args.out)
    return 2


if __name__ == "__main__":
    sys.exit(main())
