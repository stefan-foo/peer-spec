#!/usr/bin/env python3
"""Increment-0 proof harness for SPEC-008 (task T0.4).

    python scripts/proof.py p7 [--git PATH] [--out DIR]
    python scripts/proof.py p6 [--timeout SECONDS] [--dry-run] [--out DIR]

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
    invocations: list[str] = field(default_factory=list)  # exact argv and environment per numbered run

    def check(self, name: str, expected: str, observed: str, ok: bool) -> None:
        self.rows.append((name, expected, observed, ok))

    @property
    def passed(self) -> bool:
        return bool(self.rows) and all(ok for *_, ok in self.rows)

    def render(self) -> str:
        head = subprocess.run(["git", "-C", str(REPO_ROOT), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        # The harness bytes must match the commit (compared by blob id, so a staged mode-only change
        # does not count); other people's uncommitted work elsewhere in the checkout does not affect
        # what ran, so it is counted, not treated as a dirty build.
        harness = Path(__file__).resolve().relative_to(REPO_ROOT).as_posix()
        committed = subprocess.run(["git", "-C", str(REPO_ROOT), "rev-parse", f"HEAD:{harness}"], capture_output=True, text=True).stdout.strip()
        running = subprocess.run(["git", "-C", str(REPO_ROOT), "hash-object", "--", harness], capture_output=True, text=True).stdout.strip()
        harness_dirty = not committed or committed != running
        others = len(subprocess.run(["git", "-C", str(REPO_ROOT), "status", "--porcelain"], capture_output=True, text=True).stdout.splitlines())
        dirty = (f" (UNCOMMITTED CHANGES in `{harness}`)" if harness_dirty else
                 f" (`{harness}` matches this commit; {others} other uncommitted path(s) in the checkout)" if others else "")
        lines = [
            f"# Proof {self.proof} — {self.title} ({target_name()})",
            "",
            "| Field | Value |",
            "|---|---|",
            f"| Proof | {self.proof} |",
            f"| Date | {dt.datetime.now(dt.timezone.utc).strftime('%Y-%m-%d %H:%M UTC')} |",
            f"| Build commit | `{head}`{dirty} |",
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
        if self.invocations:
            lines += ["## Invocations", "", "Each numbered run as executed (`<tmp>` is the run's temporary fixture root).", "",
                      *[f"- {line}" for line in self.invocations], ""]
        return "\n".join(lines)

    def write(self, out: Path) -> Path:
        out.mkdir(parents=True, exist_ok=True)
        path = out / f"proof-{self.proof.lower()}-{target_name()}.md"
        path.write_text(self.render(), encoding="utf-8", newline="\n")
        return path




# Process-tree termination -----------------------------------------------------------------------

class RunBroken(Exception):
    """A run could not be ended cleanly: the output pipes did not drain after the tree was killed.

    This is a harness failure (exit 2), distinct from an operation that merely ran past its timeout,
    because leftover descendants may still hold the pipes."""


@dataclass
class TreeOwnership:
    """How harness runs were owned, so a report can state whether the Job Object path held for
    every run or a fallback was used."""

    assigned: int = 0
    fallbacks: list[str] = field(default_factory=list)


TREE_OWNERSHIP = TreeOwnership()


class _JobObject:
    """A Windows Job Object with KILL_ON_JOB_CLOSE, so a child's whole descendant tree dies with it.

    Killing only the `git` process leaves helpers such as `git-remote-https` holding the pipes, which
    is the orphaning REQ-053.6/§5.5 teardown must prevent. Closing the handle (or `terminate`) ends
    the entire tree. Every foreign function has explicit `restype`/`argtypes` so 64-bit handles are
    never truncated to `int`. Not available off Windows; the POSIX path uses a new session instead."""

    def __init__(self) -> None:
        import ctypes
        from ctypes import wintypes

        class _BASIC(ctypes.Structure):
            _fields_ = [
                ("PerProcessUserTimeLimit", wintypes.LARGE_INTEGER),
                ("PerJobUserTimeLimit", wintypes.LARGE_INTEGER),
                ("LimitFlags", wintypes.DWORD),
                ("MinimumWorkingSetSize", ctypes.c_size_t),
                ("MaximumWorkingSetSize", ctypes.c_size_t),
                ("ActiveProcessLimit", wintypes.DWORD),
                ("Affinity", ctypes.c_size_t),
                ("PriorityClass", wintypes.DWORD),
                ("SchedulingClass", wintypes.DWORD),
            ]

        class _IO(ctypes.Structure):
            _fields_ = [(name, ctypes.c_ulonglong) for name in (
                "ReadOperationCount", "WriteOperationCount", "OtherOperationCount",
                "ReadTransferCount", "WriteTransferCount", "OtherTransferCount")]

        class _EXT(ctypes.Structure):
            _fields_ = [
                ("BasicLimitInformation", _BASIC),
                ("IoInfo", _IO),
                ("ProcessMemoryLimit", ctypes.c_size_t),
                ("JobMemoryLimit", ctypes.c_size_t),
                ("PeakProcessMemoryUsed", ctypes.c_size_t),
                ("PeakJobMemoryUsed", ctypes.c_size_t),
            ]

        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        k32.CreateJobObjectW.restype = wintypes.HANDLE
        k32.CreateJobObjectW.argtypes = [wintypes.LPVOID, wintypes.LPCWSTR]
        k32.SetInformationJobObject.restype = wintypes.BOOL
        k32.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.POINTER(_EXT), wintypes.DWORD]
        k32.AssignProcessToJobObject.restype = wintypes.BOOL
        k32.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
        k32.TerminateJobObject.restype = wintypes.BOOL
        k32.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
        k32.CloseHandle.restype = wintypes.BOOL
        k32.CloseHandle.argtypes = [wintypes.HANDLE]
        ntdll = ctypes.WinDLL("ntdll")
        ntdll.NtResumeProcess.restype = ctypes.c_long
        ntdll.NtResumeProcess.argtypes = [wintypes.HANDLE]
        self._ctypes, self._k32, self._ntdll = ctypes, k32, ntdll
        self._handle = k32.CreateJobObjectW(None, None)
        if not self._handle:
            raise ctypes.WinError(ctypes.get_last_error())
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
        info = _EXT()
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if not k32.SetInformationJobObject(self._handle, 9, ctypes.byref(info), ctypes.sizeof(info)):
            error = ctypes.get_last_error()
            self.close()
            raise ctypes.WinError(error)

    def assign(self, process_handle: int) -> None:
        """Assign by the handle `Popen` already owns (never re-opened by PID, which could be reused)."""
        if not self._k32.AssignProcessToJobObject(self._handle, process_handle):
            raise self._ctypes.WinError(self._ctypes.get_last_error())

    def resume(self, process_handle: int) -> None:
        """Resume a process created with CREATE_SUSPENDED. `NtResumeProcess` is undocumented but
        stable; the Rust implementation (T1.17) should keep the primary thread handle from
        `CreateProcessW` and call `ResumeThread` instead."""
        status = self._ntdll.NtResumeProcess(process_handle)
        if status != 0:
            raise OSError(f"NtResumeProcess failed with NTSTATUS {status & 0xFFFFFFFF:#010x}")

    def terminate(self) -> None:
        if self._handle:
            self._k32.TerminateJobObject(self._handle, 1)

    def close(self) -> None:
        if self._handle:
            self._k32.CloseHandle(self._handle)
            self._handle = None


def run_tree(command: list[str], cwd: Path, env: dict[str, str], timeout: float) -> subprocess.CompletedProcess:
    """Run a command and, on timeout, end its whole process tree before collecting output.

    Windows: the child is created suspended, assigned to a KILL_ON_JOB_CLOSE Job Object through the
    process handle `Popen` owns, and only then resumed, so it cannot start a descendant outside the
    job (no spawn-before-assign race). If job creation or assignment fails, the run continues with a
    `taskkill /T` fallback and the event is recorded in `TREE_OWNERSHIP` for the report.

    POSIX: a new session and `killpg`. Limitation: a descendant that calls `setsid()` or `setpgid()`
    leaves the group and survives `killpg`; closing that needs a cgroup or `PR_SET_CHILD_SUBREAPER`
    on Linux, and macOS has no complete equivalent.

    A second drain that does not finish means descendants still hold the pipes, which is reported as
    a broken run ([`RunBroken`], exit 2), never as an ordinary timeout. This prototypes the ownership
    §5.5 assigns to the core; it is not itself the REQ-053.6 implementation."""
    creationflags = 0
    job: _JobObject | None = None
    if sys.platform == "win32":
        creationflags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        try:
            job = _JobObject()
            creationflags |= 0x00000004  # CREATE_SUSPENDED
        except OSError as error:
            TREE_OWNERSHIP.fallbacks.append(f"job creation failed ({error}); taskkill fallback for `{command[1:3]}`")
            job = None
    process = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace",
                               start_new_session=sys.platform != "win32", creationflags=creationflags)
    if job is not None:
        handle = int(process._handle)  # noqa: SLF001 (Popen's own process handle)
        try:
            job.assign(handle)
            TREE_OWNERSHIP.assigned += 1
        except OSError as error:
            TREE_OWNERSHIP.fallbacks.append(f"job assignment failed ({error}); taskkill fallback for `{command[1:3]}`")
        try:
            job.resume(handle)
        except OSError as error:
            process.kill()
            process.communicate()
            job.close()
            raise RunBroken(f"{command!r} could not be resumed after job assignment: {error}") from error
    try:
        try:
            stdout, stderr = process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            if job is not None:
                job.terminate()
            elif sys.platform == "win32":
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True)
            else:
                try:
                    os.killpg(process.pid, 9)
                except ProcessLookupError:
                    pass
            try:
                stdout, stderr = process.communicate(timeout=30)
            except subprocess.TimeoutExpired as broken:
                raise RunBroken(f"{command!r} did not drain after its tree was killed") from broken
            raise subprocess.TimeoutExpired(command, timeout, stdout, stderr)
        return subprocess.CompletedProcess(command, process.returncode, stdout, stderr)
    finally:
        if job is not None:
            job.close()


# P7: Git neutralisation (design §6, REQ-055.1-2, 055.7, D32, SCN-171, SCN-228) ------------------
#
# D32 (2026-10-05): repositories Peer Spec opens are the user's own and trusted; Peer Spec keeps only
# cheap defaults, and P7 proves only those. Phases:
#   1. Marker self-test: each marker records itself the way Git runs such a value.
#   2. Control pairs, one isolated fixture per kept protection: the exact Peer Spec operation runs
#      once WITHOUT the policy (its marker must run) and once under `GitPolicy` (a repository program
#      must not run; a user-level program, such as a system filter or a global helper, must still run).
#   3. One hostile fixture combining every kept key: each operation Peer Spec issues (argv from
#      `repository.rs` and `repository/deletion.rs`) runs unflagged, then under `GitPolicy`.

APP_ENV_ALLOWLIST = ("PATH", "SYSTEMROOT", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP",
                     "TMP", "TMPDIR", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA",
                     "HOMEDRIVE", "HOMEPATH")
REPOSITORY_SCOPES = ("local", "worktree")  # repository includes are reported with the including scope
SHOWN_ENV = ("HOME", "GIT_CONFIG_SYSTEM", "GIT_TERMINAL_PROMPT", "GCM_INTERACTIVE", "GIT_PAGER", "LC_ALL")


class SetupBroken(Exception):
    """A fixture step or a policy configuration read failed, so the proof cannot distinguish a
    neutralised program from one that was never reached (exit 2)."""


def sh_path(git: str | None = None) -> str:
    """The POSIX shell Git uses to run shell-valued configuration, for the marker self-test. Off
    `PATH` (for example from PowerShell), Git for Windows' own `usr/bin/sh.exe` is used."""
    found = shutil.which("sh")
    if found:
        return found
    if git:
        resolved = Path(shutil.which(git) or git).resolve()
        for parent in resolved.parents:
            for candidate in (parent / "usr" / "bin" / "sh.exe", parent / "bin" / "sh.exe"):
                if candidate.is_file():
                    return str(candidate)
    return "/bin/sh"


@dataclass
class MarkerScripts:
    """Owns the marker scripts and the markers file. Each script records its own name when run."""

    bin_dir: Path
    markers: Path
    _scripts: dict[str, Path] = field(default_factory=dict)

    def script(self, name: str) -> Path:
        if name not in self._scripts:
            path = self.bin_dir / f"{name}.sh"
            # Filters pass content through; other programs only record that they ran.
            if "filter" in name:
                body = "cat\n"
            else:
                body = ":\n"
            path.write_text(f'#!/bin/sh\necho {name} >> "{self.markers.as_posix()}"\n{body}exit 0\n',
                            encoding="utf-8", newline="\n")
            path.chmod(0o755)
            self._scripts[name] = path
        return self._scripts[name]

    def value(self, name: str) -> str:
        return self.script(name).as_posix()

    def reset(self) -> None:
        self.markers.write_text("", encoding="utf-8")

    def ran(self) -> list[str]:
        try:
            return sorted(set(self.markers.read_text(encoding="utf-8").split()))
        except OSError:
            return []


@dataclass(frozen=True)
class GitPolicy:
    """The D32/D33 invocation rules, prototyped here and implemented in Rust by T1.19.

    Every invocation: an empty app-owned hooks directory, `core.fsmonitor=false`, `core.pager=cat`,
    `protocol.ext.allow=never`, `protocol.git.allow=never`, and a reset of every driver defined in
    repository-controlled configuration (local and worktree scope, including files those include).
    Drivers from global and system configuration (Git LFS) are left alone. A driver name containing
    `=` cannot be written as `-c key=value` (Git splits at the first `=`), so it goes through
    `GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`.

    Passive inspection adds `--no-optional-locks` (a global option, before the subcommand) and
    `protocol.allow=never`, so it makes no network connection, and runs with `GCM_INTERACTIVE=never`.
    Every run has `GIT_TERMINAL_PROMPT=0`. Network operations leave credential helpers,
    `core.askPass` and `core.sshCommand` to Git's normal resolution from every scope (D33). Fetch
    passes `--upload-pack=git-upload-pack --no-recurse-submodules` and names one remote."""

    git: str
    hooks_dir: Path
    system_config: Path

    def environment(self, home: Path, passive: bool, extra: dict[str, str] | None = None) -> dict[str, str]:
        env = {key: value for key, value in os.environ.items() if key in APP_ENV_ALLOWLIST}
        env.update(HOME=str(home), GIT_TERMINAL_PROMPT="0", GIT_PAGER="cat", LC_ALL="C")
        # A temporary system config under our control stands in for the real one. GIT_CONFIG_NOSYSTEM
        # is NOT set, so the system scope stays part of normal resolution (an LFS-style driver there must keep working).
        env["GIT_CONFIG_SYSTEM"] = str(self.system_config)
        if passive:
            env["GCM_INTERACTIVE"] = "never"
        env.update(extra or {})
        return env

    def run(self, args: list[str], cwd: Path, env: dict[str, str], timeout: float = 60) -> subprocess.CompletedProcess:
        return run_tree([self.git, *args], cwd, env, timeout)

    def _config_z(self, args: list[str], repo: Path, env: dict[str, str]) -> list[str]:
        result = self.run(["config", *args], repo, env)
        if result.returncode == 1 and not result.stdout:
            return []  # no matching key
        if result.returncode != 0:
            raise SetupBroken(f"`git config {' '.join(args)}` failed: exit {result.returncode}: {(result.stderr or '').strip()[:200]}")
        return [item for item in result.stdout.split("\0") if item]

    def repository_drivers(self, repo: Path, env: dict[str, str]) -> list[tuple[str, str]]:
        """(section, driver) pairs defined in repository-controlled scopes. Section = first segment,
        driver = everything between the first and the last dot (so `filter.d.d.clean` is `d.d`)."""
        items = self._config_z(["-z", "--show-scope", "--name-only", "--get-regexp", r"^(filter|diff|merge)\."], repo, env)
        pairs: list[tuple[str, str]] = []
        for scope, key in zip(items[0::2], items[1::2]):
            if scope not in REPOSITORY_SCOPES or key.count(".") < 2:
                continue
            section = key.split(".", 1)[0]
            driver = key[len(section) + 1: key.rfind(".")]
            if (section, driver) not in pairs:
                pairs.append((section, driver))
        return pairs

    def driver_overrides(self, repo: Path, env: dict[str, str]) -> tuple[list[str], list[tuple[str, str]]]:
        """(-c flags, GIT_CONFIG_KEY_n pairs) resetting every repository-defined driver."""
        flags: list[str] = []
        env_pairs: list[tuple[str, str]] = []
        for section, driver in sorted(self.repository_drivers(repo, env)):
            if section == "filter":
                settings = [(f"filter.{driver}.{k}", "") for k in ("clean", "smudge", "process")] + [(f"filter.{driver}.required", "false")]
            elif section == "diff":
                settings = [(f"diff.{driver}.textconv", ""), (f"diff.{driver}.command", "")]
            else:
                settings = [(f"merge.{driver}.driver", "")]
            for key, value in settings:
                if "=" in driver:
                    env_pairs.append((key, value))
                else:
                    flags += ["-c", f"{key}={value}"]
        return flags, env_pairs

    def flags(self, repo: Path, env: dict[str, str], passive: bool) -> tuple[list[str], dict[str, str]]:
        driver_flags, driver_env = self.driver_overrides(repo, env)
        settings = [f"core.hooksPath={self.hooks_dir.as_posix()}", "core.fsmonitor=false", "core.pager=cat",
                    "protocol.ext.allow=never", "protocol.git.allow=never"]
        if passive:
            # A per-protocol `protocol.<name>.allow` outranks `protocol.allow`, so every configured one
            # (and the common transports) is also set to never; otherwise a repository's own
            # `protocol.http.allow=always` would let inspection connect.
            configured = self._config_z(["-z", "--name-only", "--get-regexp", r"^protocol\..+\.allow$"], repo, env)
            names = sorted({key[len("protocol."):-len(".allow")] for key in configured} | {"file", "http", "https", "ssh"})
            settings += ["protocol.allow=never", *(f"protocol.{name}.allow=never" for name in names if name not in ("ext", "git"))]
        flat = [part for setting in settings for part in ("-c", setting)] + driver_flags
        run_env = dict(env)
        if driver_env:
            run_env["GIT_CONFIG_COUNT"] = str(len(driver_env))
            for index, (key, value) in enumerate(driver_env):
                run_env[f"GIT_CONFIG_KEY_{index}"] = key
                run_env[f"GIT_CONFIG_VALUE_{index}"] = value
        return flat, run_env

    @staticmethod
    def command(args: list[str]) -> list[str]:
        """`-c remote.<n>.uploadpack=` cannot replace a repository value (Git keeps the first), the
        `--upload-pack` option can; `--no-recurse-submodules` keeps a fetch from running a
        submodule's own upload-pack. Peer Spec never pushes, so `receivepack` is never consulted."""
        if args and args[0] == "fetch":
            return ["fetch", "--upload-pack=git-upload-pack", "--no-recurse-submodules", *args[1:]]
        return args

    def invocation(self, args: list[str], repo: Path, env: dict[str, str], passive: bool) -> tuple[list[str], dict[str, str]]:
        flat, run_env = self.flags(repo, env, passive)
        full = [*flat, *self.command(args)]
        return (["--no-optional-locks", *full] if passive else full), run_env


class AuthServer(http.server.BaseHTTPRequestHandler):
    """Answers every request with 401 and counts requests, so a row can show that passive
    inspection made no network connection."""

    hits: list[str] = []

    def do_GET(self):  # noqa: N802 (http.server naming)
        AuthServer.hits.append(self.path)
        self.send_response(401)
        self.send_header("WWW-Authenticate", 'Basic realm="proof"')
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *args):
        pass


HOOKS = ["post-checkout", "reference-transaction", "post-index-change", "post-merge", "post-rewrite",
         "pre-auto-gc", "push-to-checkout", "pre-commit"]
SYSTEM_DRIVER = {"system-filter-clean", "system-filter-smudge"}
REPO_SMUDGES = {"filter-process", "filter-dotted-smudge", "filter-eq-smudge", "included-filter-smudge"}
REPO_CLEANS = {"fsmonitor", "filter-process", "filter-dotted", "filter-eq", "included-filter-clean"}


class P7Run:
    """Owns one P7 run: the fixture root, markers, policy, the numbered invocations and the rows."""

    def __init__(self, git: str, report: Report, root: Path):
        self.report, self.root = report, root
        self.bin_dir, self.hostile_hooks, self.empty_hooks, self.home = root / "bin", root / "hooks", root / "empty-hooks", root / "home"
        for directory in (self.bin_dir, self.hostile_hooks, self.empty_hooks, self.home):
            directory.mkdir()
        self.markers = MarkerScripts(self.bin_dir, root / "markers.txt")
        self.markers.reset()
        self.system_config = root / "system.gitconfig"
        self.system_config.write_text("", encoding="utf-8")
        self.policy = GitPolicy(git, self.empty_hooks, self.system_config)
        self.setup_env = self.policy.environment(self.home, passive=False)
        self.counter = 0
        self.mtime = dt.datetime.now().timestamp() + 3600

    # Reporting --------------------------------------------------------------------------------

    def display(self, text: str) -> str:
        for prefix in (str(self.root), self.root.as_posix()):
            text = text.replace(prefix, "<tmp>")
        return text

    def execute(self, label: str, argv: list[str], cwd: Path, env: dict[str, str], timeout: float = 60):
        import shlex

        self.counter += 1
        number = self.counter
        self.markers.reset()
        try:
            result = self.policy.run(argv, cwd, env, timeout)
            status, succeeded, stderr = f"exit {result.returncode}", result.returncode == 0, result.stderr or ""
        except subprocess.TimeoutExpired:
            status, succeeded, stderr = "timed out", False, ""
        ran = self.markers.ran()
        shown = [f"{key}={self.display(env[key])}" for key in SHOWN_ENV if key in env]
        shown += [f"{key}={env[key]}" for key in sorted(env) if key.startswith("GIT_CONFIG_") and key != "GIT_CONFIG_SYSTEM"]
        argv_text = " ".join(shlex.quote(part) for part in argv)
        self.report.invocations.append(f"#{number} {label}: cwd `{self.display(str(cwd))}`; env (allowlist plus) `{' '.join(shown)}`; "
                                       f"argv `git {self.display(argv_text)}`")
        return number, status, succeeded, stderr, ran

    # Fixture building (failures exit 2) -------------------------------------------------------

    def setup(self, label: str, args: list[str], cwd: Path) -> subprocess.CompletedProcess:
        result = self.policy.run(args, cwd, self.setup_env)
        if result.returncode != 0:
            raise SetupBroken(f"{label}: exit {result.returncode}: {(result.stderr or '').strip()[:200]}")
        return result

    def safe(self, label: str, args: list[str], repo: Path, passive: bool = False) -> None:
        """A state reset run under the policy itself (not measured)."""
        env = self.policy.environment(self.home, passive)
        full, run_env = self.policy.invocation(args, repo, env, passive)
        result = self.policy.run(full, repo, run_env)
        if result.returncode != 0:
            raise SetupBroken(f"{label}: exit {result.returncode}: {(result.stderr or '').strip()[:200]}")

    def config(self, repo: Path, key: str, value: str) -> None:
        self.setup(f"set {key}", ["config", "--local", "--add", key, value], repo)
        stored = self.policy.run(["config", "--local", "--get-all", key], repo, self.setup_env)
        if value not in stored.stdout.splitlines():
            raise SetupBroken(f"hostile key not stored: `{key}` = {stored.stdout.strip()!r}, wanted {value!r}")

    def new_repo(self, name: str, files: dict[str, str], attributes: str = "") -> Path:
        repo = self.root / name
        self.setup(f"init {name}", ["init", "-q", "-b", "main", str(repo)], self.root)
        self.setup(f"{name} user", ["config", "--local", "user.name", "Proof"], repo)
        self.setup(f"{name} email", ["config", "--local", "user.email", "proof@example.invalid"], repo)
        if attributes:
            files = {".gitattributes": attributes, **files}
        for relative, content in files.items():
            (repo / relative).parent.mkdir(parents=True, exist_ok=True)
            (repo / relative).write_text(content, encoding="utf-8", newline="\n")
        self.setup(f"add {name}", ["add", "."], repo)
        self.setup(f"commit {name}", ["commit", "-q", "-m", "Initial"], repo)
        return repo

    def touch(self, repo: Path) -> None:
        """Move every tracked file's mtime forward (same content and size), so `status` must hash
        content and therefore run clean filters; deterministic, unlike racy-clean timing."""
        self.mtime += 60
        listed = self.policy.run(["-c", "core.fsmonitor=false", "ls-files", "-z"], repo, self.setup_env)
        for relative in (item for item in listed.stdout.split("\0") if item):
            path = repo / relative
            if path.is_file():
                os.utime(path, (self.mtime, self.mtime))

    # Control pair -----------------------------------------------------------------------------

    def pair(self, label: str, repo: Path, make_args, *, passive: bool, control_requires: set[str],
             policy_allows: set[str] = frozenset(), policy_requires: set[str] = frozenset(),
             policy_succeeds: bool | None = None, prepare=None) -> None:
        env = self.policy.environment(self.home, passive)
        if prepare:
            prepare("ctl")
        number, status, _, _, ran = self.execute(f"control: {label}", make_args("ctl"), repo, env)
        if control_requires:
            expected = f"without the policy `{'`, `'.join(sorted(control_requires))}` runs"
            ok = control_requires <= set(ran)
        else:
            expected = "informational: what runs without the policy"
            ok = True
        observed = f"{status}; ran: {', '.join(ran) or 'nothing (no configured program reached even without the policy)'}"
        self.report.check(f"#{number} Control: {label}", expected, observed, ok)
        if prepare:
            prepare("pol")
        full, run_env = self.policy.invocation(make_args("pol"), repo, env, passive)
        number, status, succeeded, stderr, ran = self.execute(f"policy: {label}", full, repo, run_env)
        unexpected = sorted(set(ran) - set(policy_allows))
        missing = sorted(set(policy_requires) - set(ran))
        expected = "no repository program runs"
        if policy_requires:
            expected += f"; user-level `{'`, `'.join(sorted(policy_requires))}` still runs"
        ok = not unexpected and not missing
        if policy_succeeds is not None:
            expected += "; succeeds" if policy_succeeds else "; fails"
            ok = ok and succeeded == policy_succeeds
        observed = f"{status}; ran: {', '.join(ran) or 'nothing'}"
        if missing:
            observed += f"; MISSING {', '.join(missing)}"
        if not succeeded and policy_succeeds:
            observed += f"; stderr: {' '.join(stderr.split())[:140].replace('|', '/')}"
        self.report.check(f"#{number} Policy: {label}", expected, observed, ok)


def proof_p7(git: str, out: Path) -> int:
    git_version = command_version([git, "--version"])
    report = Report("P7", "Git neutralisation (D32/D33 kept protections)", {"Git": git_version, "sh": command_version([sh_path(git), "--version"])})
    if git_version.startswith("unavailable"):
        print(f"Git is unavailable: {git}", file=sys.stderr)
        return 2
    try:
        with tempfile.TemporaryDirectory(prefix="p7-") as temporary:
            return _p7_body(P7Run(git, report, Path(temporary)), git_version, out)
    except (RunBroken, SetupBroken) as broken:
        kind = "Process teardown" if isinstance(broken, RunBroken) else "Fixture setup"
        report.check(f"{kind} (harness)", "succeeds", str(broken).replace("|", "/"), False)
        report.decision = f"Harness error ({kind.lower()}): the proof cannot distinguish a neutralised program from one never reached. Fix before trusting this proof."
        report.write(out)
        print(f"BROKEN: {broken}", file=sys.stderr)
        return 2


def _p7_body(run: P7Run, git_version: str, out: Path) -> int:
    report, policy, markers, root, home = run.report, run.policy, run.markers, run.root, run.home
    sh = sh_path(policy.git)

    # ---- Phase 1: marker self-test ----
    shell_run = ["filter-clean", "uploadpack", "git-proxy", "ext-command"]
    script_run = ["fsmonitor", "hook-post-checkout"]
    self_test_ok = True
    for name, command in [(n, [sh, "-c", f"{markers.value(n)} a b"]) for n in shell_run] + [(n, [sh, markers.value(n)]) for n in script_run]:
        markers.reset()
        try:
            subprocess.run(command, input="x", capture_output=True, text=True, timeout=30)
        except (OSError, subprocess.TimeoutExpired) as error:
            raise SetupBroken(f"marker self-test could not run `{name}`: {error}") from error
        fired = name in markers.ran()
        self_test_ok = self_test_ok and fired
        report.check(f"Marker self-test: `{name}`", "records its marker", ", ".join(markers.ran()) or "nothing", fired)
    if not self_test_ok:
        raise SetupBroken("a marker script did not record its marker")

    for hook in HOOKS:
        destination = run.hostile_hooks / hook
        shutil.copyfile(markers.script(f"hook-{hook}"), destination)
        destination.chmod(0o755)

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), AuthServer)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = server.server_address[1]
    origin = f"http://127.0.0.1:{port}"

    # The system scope defines an LFS-style driver that must keep working under the policy.
    (home / ".gitconfig").write_text("", encoding="utf-8")
    run.system_config.write_text(
        f"[filter \"sysd\"]\n\tclean = {markers.value('system-filter-clean')}\n\tsmudge = {markers.value('system-filter-smudge')}\n",
        encoding="utf-8")

    def status_args(untracked_all: bool = False):
        extra = ["--untracked-files=all", "--ignored=matching"] if untracked_all else ["--untracked-files=normal"]
        return lambda tag: ["status", "--porcelain=v1", "-z", *extra]

    # ---- Phase 2: control pairs, one fixture per kept protection ----
    # Hooks through the operations that reach them: switch (post-checkout, post-index-change) and
    # branch creation (reference-transaction).
    hk = run.new_repo("c-hooks", {"notes.txt": "a\n"})
    run.setup("hk feature", ["branch", "feature"], hk)
    (hk / "notes.txt").write_text("b\n", encoding="utf-8")
    run.setup("hk commit", ["commit", "-q", "-am", "main2"], hk)
    run.config(hk, "core.hooksPath", run.hostile_hooks.as_posix())
    run.pair("`core.hooksPath` via `switch -- feature`", hk, lambda t: ["switch", "--no-overwrite-ignore", "--", "feature"],
             passive=False, control_requires={"hook-post-checkout"}, prepare=lambda t: run.safe("hk main", ["switch", "-q", "main"], hk))
    run.pair("`core.hooksPath` via `switch --no-track -c`", hk,
             lambda t: ["switch", "--no-overwrite-ignore", "--no-track", "-c", f"{t}-new", "--", "refs/heads/feature"],
             passive=False, control_requires={"hook-reference-transaction"}, prepare=lambda t: run.safe("hk main", ["switch", "-q", "main"], hk))

    fm = run.new_repo("c-fsmonitor", {"notes.txt": "a\n"})
    run.config(fm, "core.fsmonitor", markers.value("fsmonitor"))
    run.pair("`core.fsmonitor` via `status`", fm, status_args(), passive=True, control_requires={"fsmonitor"})

    for name, attributes, keys, marker in [
        ("c-clean", "*.md filter=evil\n", [("filter.evil.clean", "filter-clean")], "filter-clean"),
        ("c-process", "*.md filter=evil\n", [("filter.evil.process", "filter-process")], "filter-process"),
        ("c-dotted", "*.md filter=d.d\n", [("filter.d.d.clean", "filter-dotted")], "filter-dotted"),
        ("c-equals", "*.md filter=a=b\n", [("filter.a=b.clean", "filter-eq")], "filter-eq"),
    ]:
        repo = run.new_repo(name, {"notes.md": "# Notes\n"}, attributes)
        for key, value in keys:
            run.config(repo, key, markers.value(value))
        run.pair(f"repository `{keys[0][0]}` via `status` (mtime moved, same content)", repo, status_args(), passive=True,
                 control_requires={marker}, prepare=lambda t, r=repo: run.touch(r))
        if name == "c-equals":
            # Finding: `-c` cannot reset an `=`-named driver (Git splits at the first `=`).
            env = policy.environment(home, passive=True)
            run.touch(repo)
            number, status, _, _, ran = run.execute("`-c` attempt on an `=`-named driver",
                                                    ["--no-optional-locks", "-c", "filter.a=b.clean=", "-c", "filter.a=b.smudge=",
                                                     "-c", "filter.a=b.process=", "status", "--porcelain=v1", "-z", "--untracked-files=normal"], repo, env)
            report.check(f"#{number} Finding: `-c filter.a=b.clean=` does not reset `filter.a=b`", "`filter-eq` still runs, so `GIT_CONFIG_KEY_n` is required",
                         f"{status}; ran: {', '.join(ran) or 'nothing'}", "filter-eq" in ran)

    inc = run.new_repo("c-include", {"notes.md": "# Notes\n"}, "*.md filter=inc\n")
    inc_file = inc / ".git" / "inc.config"
    inc_file.write_text(f"[filter \"inc\"]\n\tclean = {markers.value('included-filter-clean')}\n", encoding="utf-8")
    run.config(inc, "include.path", inc_file.as_posix())
    run.pair("repository `include.path` driver via `status`", inc, status_args(), passive=True,
             control_requires={"included-filter-clean"}, prepare=lambda t: run.touch(inc))

    sm = run.new_repo("c-smudge", {"notes.md": "# Notes\n"}, "*.md filter=evil\n")
    run.config(sm, "filter.evil.smudge", markers.value("filter-smudge"))
    run.pair("repository `filter.<n>.smudge` via `worktree add --detach`", sm,
             lambda t: ["worktree", "add", "--detach", "--", (root / f"c-smudge-{t}").as_posix(), "refs/heads/main"],
             passive=False, control_requires={"filter-smudge"}, policy_succeeds=True)

    sysrepo = run.new_repo("c-system", {"notes.sys": "x\n"}, "*.sys filter=sysd\n")
    run.pair("system-scope (LFS-style) driver via `status`", sysrepo, status_args(), passive=True,
             control_requires={"system-filter-clean"}, policy_allows=SYSTEM_DRIVER, policy_requires={"system-filter-clean"},
             prepare=lambda t: run.touch(sysrepo))
    run.pair("system-scope (LFS-style) driver via `worktree add --detach`", sysrepo,
             lambda t: ["worktree", "add", "--detach", "--", (root / f"c-system-{t}").as_posix(), "refs/heads/main"],
             passive=False, control_requires={"system-filter-smudge"}, policy_allows=SYSTEM_DRIVER,
             policy_requires={"system-filter-smudge"}, policy_succeeds=True)

    upstream = root / "c-upstream.git"
    run.setup("upstream", ["init", "-q", "--bare", str(upstream)], root)
    up = run.new_repo("c-uploadpack", {"notes.txt": "a\n"})
    run.setup("up push", ["push", "-q", upstream.as_posix(), "main"], up)
    run.config(up, "remote.local.url", upstream.as_posix())
    run.config(up, "remote.local.fetch", "+refs/heads/*:refs/remotes/local/*")
    run.config(up, "remote.local.uploadpack", markers.value("uploadpack"))
    run.pair("`remote.<n>.uploadpack` via `fetch local`", up, lambda t: ["fetch", "local", "--prune", "--no-tags"],
             passive=False, control_requires={"uploadpack"}, policy_succeeds=True)
    # With a single remote `fetch --all` fetches in-process and honours `--upload-pack`; with two or
    # more it spawns one child fetch per remote, which drops it. Add a second remote for the finding.
    run.config(up, "remote.second.url", upstream.as_posix())
    run.config(up, "remote.second.fetch", "+refs/heads/*:refs/remotes/second/*")
    env = policy.environment(home, passive=False)
    flat, run_env = policy.flags(up, env, passive=False)
    number, status, _, _, ran = run.execute("`fetch --all` under the policy flags",
                                            [*flat, "fetch", "--upload-pack=git-upload-pack", "--no-recurse-submodules", "--all", "--prune", "--no-tags"], up, run_env)
    report.check(f"#{number} Finding: `fetch --all` with two remotes (must not be used)", "`uploadpack` runs: per-remote child fetches drop `--upload-pack`",
                 f"{status}; ran: {', '.join(ran) or 'nothing'}", "uploadpack" in ran)

    # Submodule recursion on fetch: the submodule's own upload-pack.
    sub_up = root / "c-sub-up.git"
    super_up = root / "c-super-up.git"
    sub = run.new_repo("c-sub", {"a.txt": "a\n"})
    run.setup("sub bare", ["clone", "-q", "--bare", str(sub), str(sub_up)], root)
    sup = run.new_repo("c-super", {"top.txt": "t\n"})
    run.setup("submodule add", ["-c", "protocol.file.allow=always", "submodule", "add", "-q", sub_up.as_posix(), "sub"], sup)
    run.setup("super commit", ["commit", "-q", "-m", "sub"], sup)
    run.setup("super bare", ["clone", "-q", "--bare", str(sup), str(super_up)], root)
    run.config(sup, "remote.origin.url", super_up.as_posix())
    run.config(sup, "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*")
    run.config(sup, "fetch.recurseSubmodules", "true")
    run.config(sup / "sub", "remote.origin.uploadpack", markers.value("sub-uploadpack"))
    run.config(sup / "sub", "protocol.file.allow", "always")
    run.pair("submodule `remote.origin.uploadpack` via recursing `fetch origin`", sup, lambda t: ["fetch", "origin", "--prune", "--no-tags"],
             passive=False, control_requires={"sub-uploadpack"}, policy_succeeds=True)

    gp = run.new_repo("c-gitproxy", {"notes.txt": "a\n"})
    for key, value in [("remote.gp.url", "git://proof.invalid/repo.git"), ("remote.gp.fetch", "+refs/heads/*:refs/remotes/gp/*"),
                       ("protocol.git.allow", "always"), ("core.gitProxy", markers.value("git-proxy"))]:
        run.config(gp, key, value)
    run.pair("`core.gitProxy` (repository also sets `protocol.git.allow=always`) via `fetch gp`", gp,
             lambda t: ["fetch", "gp", "--prune", "--no-tags"], passive=False, control_requires={"git-proxy"}, policy_succeeds=False)

    ext = run.new_repo("c-ext", {"notes.txt": "a\n"})
    for key, value in [("remote.ext.url", f"ext::{sh} {markers.value('ext-command')} %S repo"), ("remote.ext.fetch", "+refs/heads/*:refs/remotes/ext/*"),
                       ("remote.ext2.url", "exturl://repo"), ("remote.ext2.fetch", "+refs/heads/*:refs/remotes/ext2/*"),
                       (f"url.ext::{sh} {markers.value('ext-insteadof')} .insteadOf", "exturl://"), ("protocol.ext.allow", "always")]:
        run.config(ext, key, value)
    run.pair("`ext::` remote (repository also sets `protocol.ext.allow=always`) via `fetch ext`", ext,
             lambda t: ["fetch", "ext", "--prune", "--no-tags"], passive=False, control_requires={"ext-command"}, policy_succeeds=False)
    run.pair("`url.<base>.insteadOf` rewriting to `ext::` via `fetch ext2`", ext,
             lambda t: ["fetch", "ext2", "--prune", "--no-tags"], passive=False, control_requires={"ext-insteadof"}, policy_succeeds=False)

    # ---- Phase 3: one hostile fixture, every operation Peer Spec issues ----
    hostile_upstream = root / "hostile-upstream.git"
    run.setup("hostile upstream", ["init", "-q", "--bare", str(hostile_upstream)], root)
    hostile = run.new_repo("hostile", {"notes.md": "# Notes\n", "data.bin": "bin\n", "file.eq": "eq\n", "file.inc": "inc\n",
                                       "file.sys": "sys\n", "docs/spec/requirements.md": "# Req\n"},
                           "*.bin filter=evil\n*.md filter=d.d\n*.eq filter=a=b\n*.inc filter=included\n*.sys filter=sysd\n")
    run.setup("hostile feature", ["switch", "-q", "-c", "feature"], hostile)
    for relative in ("feature.md", "feature.bin", "feature.eq", "feature.inc", "feature.sys"):
        (hostile / relative).write_text(f"{relative}\n", encoding="utf-8", newline="\n")
    run.setup("hostile add feature", ["add", "."], hostile)
    run.setup("hostile commit feature", ["commit", "-q", "-m", "Feature"], hostile)
    run.setup("hostile main", ["switch", "-q", "main"], hostile)
    for branch in ("rb", "rb2"):
        run.setup(f"hostile {branch}", ["branch", branch, "feature"], hostile)
    run.setup("hostile push", ["push", "-q", hostile_upstream.as_posix(), "main", "feature", "rb", "rb2"], hostile)
    for branch in ("rb", "rb2"):
        run.setup(f"hostile delete {branch}", ["branch", "-q", "-D", branch], hostile)
    run.config(hostile, "remote.local.url", hostile_upstream.as_posix())
    run.config(hostile, "remote.local.fetch", "+refs/heads/*:refs/remotes/local/*")
    run.setup("hostile tracking refs", ["fetch", "-q", "local"], hostile)
    head = run.setup("hostile head", ["rev-parse", "HEAD"], hostile).stdout.strip()
    included = hostile / ".git" / "included.config"
    included.write_text(f"[filter \"included\"]\n\tclean = {markers.value('included-filter-clean')}\n\tsmudge = {markers.value('included-filter-smudge')}\n",
                        encoding="utf-8")
    hostile_keys = [
        ("filter.evil.process", markers.value("filter-process")),
        ("filter.d.d.clean", markers.value("filter-dotted")),
        ("filter.d.d.smudge", markers.value("filter-dotted-smudge")),
        ("filter.a=b.clean", markers.value("filter-eq")),
        ("filter.a=b.smudge", markers.value("filter-eq-smudge")),
        ("include.path", included.as_posix()),
        ("core.fsmonitor", markers.value("fsmonitor")),
        ("core.hooksPath", run.hostile_hooks.as_posix()),
        ("core.pager", markers.value("pager")),
        ("remote.local.uploadpack", markers.value("uploadpack")),
        ("remote.http.url", f"{origin}/repo.git"),
        ("remote.http.fetch", "+refs/heads/*:refs/remotes/http/*"),
        ("remote.gp.url", "git://proof.invalid/repo.git"),
        ("remote.gp.fetch", "+refs/heads/*:refs/remotes/gp/*"),
        ("protocol.git.allow", "always"),
        ("core.gitProxy", markers.value("git-proxy")),
        ("remote.ext.url", f"ext::{sh} {markers.value('ext-command')} %S repo"),
        ("remote.ext.fetch", "+refs/heads/*:refs/remotes/ext/*"),
        ("protocol.ext.allow", "always"),
        ("protocol.http.allow", "always"),
    ]
    for key, value in hostile_keys:
        run.config(hostile, key, value)
    drivers = policy.repository_drivers(hostile, run.setup_env)
    report.check("Repository driver enumeration on the hostile fixture", "`evil`, `d.d`, `a=b`, `included` found; system `sysd` not reset",
                 ", ".join(f"{s}.{d}" for s, d in drivers),
                 {("filter", "evil"), ("filter", "d.d"), ("filter", "a=b"), ("filter", "included")} <= set(drivers) and ("filter", "sysd") not in drivers)

    touch = lambda t: run.touch(hostile)  # noqa: E731
    to_main = lambda t: run.safe("hostile back to main", ["switch", "-q", "--discard-changes", "main"], hostile)  # noqa: E731
    passive_ops = [
        ("`status --porcelain=v1 -z --untracked-files=normal` (inspection)", status_args(), REPO_CLEANS, SYSTEM_DRIVER, {"system-filter-clean"}, touch),
        ("`status ... --untracked-files=all --ignored=matching` (delete guard)", status_args(True), REPO_CLEANS, SYSTEM_DRIVER, {"system-filter-clean"}, touch),
        ("`for-each-ref --format=%(refname)%00%(symref)`", lambda t: ["for-each-ref", "--format=%(refname)%00%(symref)", "refs/heads", "refs/remotes"], set(), set(), set(), None),
        ("`for-each-ref --contains HEAD`", lambda t: ["for-each-ref", "--contains", "HEAD", "--format=%(refname)", "refs/heads", "refs/remotes", "refs/tags"], set(), set(), set(), None),
        ("`worktree list --porcelain -z`", lambda t: ["worktree", "list", "--porcelain", "-z"], set(), set(), set(), None),
        ("`ls-tree -r -z --full-tree <head> -- docs/`", lambda t: ["ls-tree", "-r", "-z", "--full-tree", head, "--", "docs/"], set(), set(), set(), None),
        ("`rev-parse --path-format=absolute --git-common-dir`", lambda t: ["rev-parse", "--path-format=absolute", "--git-common-dir"], set(), set(), set(), None),
        ("`rev-parse --verify <ref>^{commit}`", lambda t: ["rev-parse", "--verify", "refs/heads/feature^{commit}"], set(), set(), set(), None),
        ("`rev-parse --verify --quiet HEAD`", lambda t: ["rev-parse", "--verify", "--quiet", "HEAD"], set(), set(), set(), None),
        ("`symbolic-ref --quiet --short HEAD`", lambda t: ["symbolic-ref", "--quiet", "--short", "HEAD"], set(), set(), set(), None),
        ("`check-ref-format refs/heads/<n>`", lambda t: ["check-ref-format", "refs/heads/proof/new"], set(), set(), set(), None),
    ]
    AuthServer.hits.clear()
    for label, make_args, control, allows, requires, prepare in passive_ops:
        run.pair(f"hostile: {label}", hostile, make_args, passive=True, control_requires=control, policy_allows=allows,
                 policy_requires=requires, policy_succeeds=True, prepare=prepare)

    passive_hits = len(AuthServer.hits)
    report.check("Phase 3 passive operations: requests to the fixture's HTTP remote", "none (inspection makes no network connection)",
                 f"{passive_hits} request(s)", passive_hits == 0)
    # Guard demonstration (not a Peer Spec operation): a network command on the same fixture
    # connects without the policy and is refused by `protocol.allow=never` under it.
    env = policy.environment(home, passive=True)
    AuthServer.hits.clear()
    number, status, _, _, _ = run.execute("guard control: `ls-remote http`", ["ls-remote", "http"], hostile, env)
    hits = len(AuthServer.hits)
    report.check(f"#{number} Control: `ls-remote http` without the policy (guard demonstration)", "connects to the fixture's HTTP remote",
                 f"{status}; {hits} request(s)", hits > 0)
    AuthServer.hits.clear()
    full, run_env = policy.invocation(["ls-remote", "http"], hostile, env, passive=True)
    number, status, succeeded, stderr, _ = run.execute("guard policy: `ls-remote http`", full, hostile, run_env)
    hits = len(AuthServer.hits)
    report.check(f"#{number} Policy: `ls-remote http` under the passive policy", "no connection; fails with a protocol refusal",
                 f"{status}; {hits} request(s); stderr: {' '.join(stderr.split())[:100].replace('|', '/')}",
                 hits == 0 and not succeeded and "not allowed" in stderr.lower())
    AuthServer.hits.clear()
    number, status, _, _, _ = run.execute("finding: `protocol.allow=never` alone", ["-c", "protocol.allow=never", "ls-remote", "http"], hostile, env)
    hits = len(AuthServer.hits)
    report.check(f"#{number} Finding: `-c protocol.allow=never` alone, repository sets `protocol.http.allow=always`",
                 "connects: a per-protocol key outranks `protocol.allow`, so the policy also sets each `protocol.<name>.allow=never`",
                 f"{status}; {hits} request(s)", hits > 0)

    checkout_control = {"hook-post-checkout"} | REPO_SMUDGES
    run.pair("hostile: `switch --no-overwrite-ignore -- feature`", hostile, lambda t: ["switch", "--no-overwrite-ignore", "--", "feature"],
             passive=False, control_requires=checkout_control, policy_allows=SYSTEM_DRIVER, policy_requires={"system-filter-smudge"},
             policy_succeeds=True, prepare=to_main)
    run.pair("hostile: `switch --no-overwrite-ignore --no-track -c <n> -- refs/heads/feature`", hostile,
             lambda t: ["switch", "--no-overwrite-ignore", "--no-track", "-c", f"{t}-new", "--", "refs/heads/feature"],
             passive=False, control_requires={"hook-post-checkout", "hook-reference-transaction"} | REPO_SMUDGES,
             policy_allows=SYSTEM_DRIVER, policy_requires={"system-filter-smudge"}, policy_succeeds=True, prepare=to_main)
    run.pair("hostile: `switch --no-overwrite-ignore --track -c <n> -- refs/remotes/local/rb`", hostile,
             lambda t: ["switch", "--no-overwrite-ignore", "--track", "-c", f"{t}-rb", "--", "refs/remotes/local/rb"],
             passive=False, control_requires={"hook-post-checkout", "hook-reference-transaction"} | REPO_SMUDGES,
             policy_allows=SYSTEM_DRIVER, policy_requires={"system-filter-smudge"}, policy_succeeds=True, prepare=to_main)
    to_main("ctl")

    def free_feature(tag: str) -> None:
        if tag == "pol":
            run.safe("remove control worktree", ["worktree", "remove", "--force", "--", (root / "wt-ctl-plain").as_posix()], hostile)
    worktree_forms = [
        ("`worktree add -- <path> feature`", lambda t: ["worktree", "add", "--", (root / f"wt-{t}-plain").as_posix(), "feature"], free_feature, set()),
        ("`worktree add --detach -- <path> refs/heads/feature`", lambda t: ["worktree", "add", "--detach", "--", (root / f"wt-{t}-detach").as_posix(), "refs/heads/feature"], None, set()),
        ("`worktree add --no-track -b <n> -- <path> refs/heads/feature`", lambda t: ["worktree", "add", "--no-track", "-b", f"{t}-wt", "--", (root / f"wt-{t}-new").as_posix(), "refs/heads/feature"], None, {"hook-reference-transaction"}),
        ("`worktree add --track -b <n> -- <path> refs/remotes/local/rb2`", lambda t: ["worktree", "add", "--track", "-b", f"{t}-wtrb", "--", (root / f"wt-{t}-track").as_posix(), "refs/remotes/local/rb2"], None, {"hook-reference-transaction"}),
    ]
    for label, make_args, prepare, extra in worktree_forms:
        run.pair(f"hostile: {label}", hostile, make_args, passive=False, control_requires=checkout_control | extra,
                 policy_allows=SYSTEM_DRIVER, policy_requires={"system-filter-smudge"}, policy_succeeds=True, prepare=prepare)
    run.pair("hostile: `worktree remove -- <path>` (detached worktree)", hostile,
             lambda t: ["worktree", "remove", "--", (root / f"wt-{t}-detach").as_posix()], passive=False, control_requires=set(),
             policy_allows=SYSTEM_DRIVER, policy_succeeds=True)

    network_ops = [
        ("`fetch local --prune --no-tags`", "local", {"uploadpack"}, set(), set(), True),
        ("`fetch gp --prune --no-tags` (`git://`)", "gp", {"git-proxy"}, set(), set(), False),
        ("`fetch ext --prune --no-tags` (`ext::`)", "ext", {"ext-command"}, set(), set(), False),
    ]
    for label, remote, control, allows, requires, succeeds in network_ops:
        run.pair(f"hostile: {label}", hostile, lambda t, r=remote: ["fetch", r, "--prune", "--no-tags"], passive=False,
                 control_requires=control, policy_allows=allows, policy_requires=requires, policy_succeeds=succeeds)
    server.shutdown()

    report.check("Process-tree ownership (harness)", "each run created suspended and assigned to a kill-on-close Job Object; fallbacks recorded",
                 f"assigned: {TREE_OWNERSHIP.assigned}; fallbacks: {len(TREE_OWNERSHIP.fallbacks)}"
                 + (f" ({'; '.join(TREE_OWNERSHIP.fallbacks[:3])})" if TREE_OWNERSHIP.fallbacks else ""), True)
    for key, reason in [
        ("`diff.<n>.textconv`, `diff.<n>.command`, `diff.external`", "Peer Spec runs no diff, log -p or show"),
        ("`merge.<n>.driver`", "Peer Spec never merges (switch without `-m`)"),
        ("`gpg.program`, `gpg.ssh.program`", "Peer Spec never signs or verifies signatures"),
        ("`core.editor`", "Peer Spec runs no interactive commit or rebase"),
        ("`remote.<n>.receivepack`", "Peer Spec never pushes"),
        ("`core.pager`", "Git starts no pager when stdout is a pipe; Peer Spec always pipes (`core.pager=cat` kept as a cheap default). Set in the hostile fixture; no row ran it"),
    ]:
        report.check(f"Not reached by any Peer Spec operation: {key}", "no control (not claimed neutralised)", reason, True)
    for item in [
        "a submodule's own filters during `status` (dirty-submodule detection and the delete guard keep working)",
        "`includeIf` targets that apply only in another worktree or on another branch (run by `worktree add`)",
        "repository-local `http.proxy`, `http.sslVerify` and `http.<url>.*`",
        "`core.alternateRefsCommand` (reached by fetch in a repository with alternates). `-c core.alternateRefsCommand=` is NOT kept: it does not unset the key "
        "but makes Git try to spawn an empty command, printing `error: cannot spawn` on every such fetch, which would pollute the progress stream and failure classification",
    ]:
        report.check(f"Accepted per D32 (not tested further): {item.split(' (')[0]}", "no mitigation", item, True)

    report.steps = [
        "Phase 1: run each marker the way Git runs such a value (via `sh -c` or as a script) and require that it records itself.",
        "Phase 2: one fixture per kept protection. The exact Peer Spec operation runs once WITHOUT the policy and must run the repository's marker (Control row), "
        "then under `GitPolicy` (Policy row): no repository program may run, and the system-scope LFS-style driver must still run.",
        "Phase 3: one hostile fixture sets every kept key (process, dotted `d.d`, `=`-named `a=b` and `include.path` drivers, fsmonitor, hooks, pager, uploadpack, "
        "`git://` with `core.gitProxy`, `ext::`, and the repository's own `protocol.git.allow=always`/`protocol.ext.allow=always`) plus an HTTP remote. Every operation in `repository.rs` and "
        "`repository/deletion.rs` runs unflagged, then under the policy (fetch per remote: local, `git://`, `ext::`). Status runs move tracked files' mtime forward first so clean filters must run. "
        "An HTTP fixture server counts requests to show passive inspection makes no network connection.",
        "Environment for every run (control and policy): allowlist plus `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat`, `LC_ALL=C`, `GIT_CONFIG_SYSTEM` = a temporary system config "
        "(no `GIT_CONFIG_NOSYSTEM`), `GCM_INTERACTIVE=never` for inspection; HOME is an empty temporary user config. Exact argv per row: Invocations.",
        "Setup or configuration-read failures end the run with exit 2.",
    ]
    program_data = Path(os.environ.get("PROGRAMDATA", "C:/ProgramData")) / "Git" / "config"
    report.notes += [
        "Kept protections (D32) and how they are applied: see `GitPolicy`. Drivers are enumerated with `git config -z --show-scope --name-only --get-regexp '^(filter|diff|merge)\\.'` "
        "and only `local`/`worktree` scope entries (repository includes report the including scope) are reset; section = first segment, driver = up to the last dot.",
        "A driver name containing `=` is selectable from `.gitattributes` (`filter=a=b`) and cannot be reset with `-c` (shown above); the policy passes it through "
        "`GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`. Driver names with spaces cannot be selected from `.gitattributes`, so that case is moot.",
        "Authentication (D33): network operations use Git's normal resolution of credential helpers, `core.askPass` and `core.sshCommand` from every scope, including the "
        "repository's own; they are not tested here. Passive inspection makes no network connection and shows no prompts (`GIT_TERMINAL_PROMPT=0`, "
        "`GCM_INTERACTIVE=never`). A repository's own `protocol.<name>.allow=always` outranks `-c protocol.allow=never` (shown above), so the policy also sets "
        "`protocol.<name>.allow=never` for `file`, `http`, `https`, `ssh` and every `protocol.*.allow` key found in configuration.",
        "`fetch --all` honours `--upload-pack` with a single remote (fetched in-process) and drops it with two or more (one child fetch per remote, shown above); Peer Spec fetches each remote by name.",
        "Harness process ownership: on Windows each run is created suspended, assigned to a kill-on-close Job Object through `Popen`'s own handle, then resumed (`NtResumeProcess`; T1.17 "
        "should use `ResumeThread` on the primary thread). On POSIX the harness uses a new session and `killpg`; a descendant that calls `setsid()` escapes it (not exercised here).",
        "`--no-optional-locks` is a global option and must precede the subcommand (`git --no-optional-locks status`); `status --no-optional-locks` is rejected.",
        "A repository driver that reuses the name of a global/system driver (for example a local `filter.lfs.*`) is reset as a whole, which also disables the user's LFS for that repository.",
        "`--no-recurse-submodules` is applied to fetch only (D32). A repository with `submodule.recurse=true` makes `switch` recurse into submodules; their drivers then run during checkout "
        "(accepted with the D32 submodule item; not tested).",
        f"Git for Windows also reads `%PROGRAMDATA%\\Git\\config`, which `GIT_CONFIG_SYSTEM` may not replace. On this host it is {'PRESENT' if program_data.exists() else 'absent'}, so it "
        "did not affect the fixtures; not exercised.",
        "The Git 2.36 run is still open (not installed on this host); this report is for " + git_version + ".",
    ]
    report.decision = (
        "Passed: every kept D32 protection has a firing control on its own fixture and on the hostile fixture, and under `GitPolicy` no repository program ran for any "
        "operation Peer Spec issues, while the system-scope LFS-style driver still ran, and passive inspection made no network connection. "
        "REQ-055.1 as revised by D32/D33 holds on this Git version. The Git 2.36 run stays open."
        if report.passed else
        "Failed: see the rows marked **no**. A Control row that fails means the key was not reached (the matching Policy row proves nothing); a Policy row that fails means a "
        "repository program ran, or a user-level program the policy must keep did not."
    )
    path = report.write(out)
    print(f"{'passed' if report.passed else 'FAILED'}: {path}")
    return 0 if report.passed else 1


# P8: provider executable resolution (design §5.5, REQ-053.5, SCN-168, DR-38) --------------------

import hashlib


@dataclass
class Candidate:
    source: str
    path: Path
    exists: bool = False
    native: bool = False
    version: str = ""
    identity: str = ""
    reads_config: bool | None = None
    probe_note: str = ""
    helpers: str = ""


PE_MACHINES = {0x8664: "x86_64", 0xAA64: "aarch64", 0x014C: "i386", 0x01C4: "arm"}
ELF_MACHINES = {0x3E: "x86_64", 0xB7: "aarch64"}
MACHO_CPUS = {0x01000007: "x86_64", 0x0100000C: "aarch64"}


def is_native_executable(path: Path) -> tuple[bool, str]:
    """Return (native, note) for the host target. Reads only header bytes: on Windows the PE
    machine type (x64 vs arm64) must match the target, not only the `MZ` stub; ELF `e_machine` and
    Mach-O `cputype` likewise. Reparse points / App Execution Aliases and permission errors are
    reported, not silently treated as non-native."""
    import struct

    want = target_triple().split("-")[0]
    try:
        with path.open("rb") as handle:
            head = handle.read(4096)
    except PermissionError as error:
        return (False, f"permission error reading header ({error.__class__.__name__})")
    except OSError as error:
        return (False, f"header unreadable ({error.__class__.__name__})")
    if sys.platform == "win32":
        if head[:2] != b"MZ":
            try:
                size = path.stat().st_size
            except OSError:
                size = -1
            if size == 0:
                return (False, "zero-byte reparse point (App Execution Alias); not a native executable to launch")
            return (False, f"header {head[:4]!r} is not MZ")
        offset = struct.unpack_from("<I", head, 0x3C)[0] if len(head) >= 0x40 else -1
        if offset < 0 or offset + 6 > len(head) or head[offset:offset + 4] != b"PE\0\0":
            return (False, "MZ stub without a PE header in the first 4 KiB")
        machine = struct.unpack_from("<H", head, offset + 4)[0]
        arch = PE_MACHINES.get(machine, f"unknown {machine:#06x}")
        return (arch == want, f"PE machine {machine:#06x} ({arch})" + ("" if arch == want else f", target is {want}"))
    if head[:4] == b"\x7fELF" and len(head) >= 20:
        machine = struct.unpack_from("<H" if head[5] == 1 else ">H", head, 18)[0]
        arch = ELF_MACHINES.get(machine, f"unknown {machine:#x}")
        return (arch == want, f"ELF machine {arch}")
    if head[:4] == b"\xcf\xfa\xed\xfe" and len(head) >= 8:
        arch = MACHO_CPUS.get(struct.unpack_from("<I", head, 4)[0], "unknown")
        return (arch == want, f"Mach-O {arch}")
    if head[:4] == b"\xca\xfe\xba\xbe":
        return (True, "universal Mach-O (slices not inspected)")
    return (False, f"header {head[:4]!r} is not a native format")


def file_identity(path: Path) -> str:
    try:
        stat = path.stat()
        digest = hashlib.sha256()
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1 << 20), b""):
                digest.update(chunk)
        return f"{stat.st_size} bytes, mtime {dt.datetime.fromtimestamp(stat.st_mtime, dt.timezone.utc):%Y-%m-%dT%H:%M:%SZ}, sha256 {digest.hexdigest()[:16]}"
    except OSError as error:
        return f"identity unavailable ({error.__class__.__name__})"


def target_triple() -> str:
    machine = platform.machine().lower()
    arm = machine in ("arm64", "aarch64")
    if sys.platform == "win32":
        return "aarch64-pc-windows-msvc" if arm else "x86_64-pc-windows-msvc"
    if sys.platform == "darwin":
        return "aarch64-apple-darwin" if arm else "x86_64-apple-darwin"
    return "aarch64-unknown-linux-gnu" if arm else "x86_64-unknown-linux-gnu"


def npm_layout_candidates(prefixes: list[Path]) -> list[tuple[str, Path]]:
    """Resolve the native binary from the npm package's own metadata, never through its shims."""
    import json

    triple = target_triple()
    binary = "codex.exe" if sys.platform == "win32" else "codex"
    found: list[tuple[str, Path]] = []
    for prefix in prefixes:
        root = prefix / "node_modules" / "@openai" / "codex"
        manifest = root / "package.json"
        if not manifest.is_file():
            continue
        try:
            optional = json.loads(manifest.read_text(encoding="utf-8")).get("optionalDependencies", {})
        except (OSError, ValueError):
            continue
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
        result = subprocess.run(
            ["powershell", "-NoProfile", "-Command",
             "Get-AppxPackage OpenAI.Codex | Sort-Object Version -Descending | ForEach-Object { $_.InstallLocation }"],
            capture_output=True, text=True, encoding="utf-8", errors="replace")
        for location in (line.strip() for line in result.stdout.splitlines() if line.strip()):
            found.append(("Codex desktop app package (MSIX `OpenAI.Codex`)", Path(location) / "app" / "resources" / "codex.exe"))
        local = Path(os.environ.get("LOCALAPPDATA", ""))
        found.append(("Standalone installer (assumed `%LOCALAPPDATA%\\Programs\\OpenAI\\Codex`)", local / "Programs" / "OpenAI" / "Codex" / "codex.exe"))
    elif sys.platform == "darwin":
        found.append(("Codex desktop app", Path("/Applications/Codex.app/Contents/Resources/codex")))
    return found


def path_candidates() -> tuple[list[tuple[str, Path]], list[Path]]:
    """PATH entries: quotes stripped, relative entries skipped. On Windows only `.exe` is a launch
    candidate; `.cmd`/`.bat`/`.ps1`/extensionless are recorded as shims."""
    ordered: list[tuple[str, Path]] = []
    shims: list[Path] = []
    names = ["codex.exe", "codex.cmd", "codex.bat", "codex.ps1", "codex"] if sys.platform == "win32" else ["codex"]
    for raw in os.environ.get("PATH", "").split(os.pathsep):
        entry = raw.strip().strip('"')
        if not entry:
            continue
        entry_path = Path(entry)
        if not entry_path.is_absolute():
            continue
        for name in names:
            path = entry_path / name
            if path.is_file():
                if sys.platform == "win32" and path.suffix.lower() != ".exe":
                    shims.append(path)
                else:
                    ordered.append(("`PATH`", path))
    return ordered, shims


def probe_reads_config(path: Path, cwd: str) -> tuple[bool | None, str]:
    """Decide whether the candidate reads and can load the user's Codex configuration.

    Three runs of `features list`, none of which writes to the user's `~/.codex`:
      1. `CODEX_HOME` = a temporary directory with an EMPTY `config.toml`: the baseline. If this
         fails (for example a build without the `features` subcommand), the answer is unknown.
      2. `CODEX_HOME` = a temporary directory with INVALID TOML: must fail and mention the config,
         which proves the binary reads `$CODEX_HOME/config.toml`. Otherwise unknown.
      3. The user's own environment: success means the user's configuration loads; failure (after
         1 and 2 passed) means it is read but cannot be loaded by this build.
    A timeout or OSError is unknown, never a definite answer."""
    def run(env_home: str | None) -> subprocess.CompletedProcess | None:
        env = dict(os.environ)
        if env_home is not None:
            env["CODEX_HOME"] = env_home
        try:
            return subprocess.run([str(path), "features", "list"], cwd=cwd, env=env, capture_output=True,
                                  text=True, encoding="utf-8", errors="replace", timeout=60)
        except (OSError, subprocess.TimeoutExpired):
            return None

    def collapse(text: str) -> str:
        return " ".join((text or "").split())[:160].replace("|", "/")

    with tempfile.TemporaryDirectory(prefix="p8-codex-home-") as empty_home, tempfile.TemporaryDirectory(prefix="p8-codex-bad-") as bad_home:
        (Path(empty_home) / "config.toml").write_text("", encoding="utf-8")
        (Path(bad_home) / "config.toml").write_text("this is [not valid toml\n", encoding="utf-8")
        baseline = run(empty_home)
        bad = run(bad_home)
    if baseline is None or baseline.returncode != 0:
        detail = "timed out or could not run" if baseline is None else f"exit {baseline.returncode}: {collapse(baseline.stderr)}"
        return (None, f"`features list` fails even with an empty config ({detail}); config load unknown")
    if bad is None or bad.returncode == 0 or "config" not in (bad.stderr + bad.stdout).lower():
        detail = "timed out" if bad is None else f"exit {bad.returncode}"
        return (None, f"invalid TOML under a temporary `CODEX_HOME` did not produce a config error ({detail}); config load unknown")
    plain = run(None)
    if plain is None:
        return (None, "reads `$CODEX_HOME/config.toml` (invalid TOML fails); the run with the user's config timed out; unknown")
    if plain.returncode == 0:
        return (True, "reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) and loads the user's configuration")
    return (False, f"reads `$CODEX_HOME/config.toml` (invalid TOML fails, empty succeeds) but the user's configuration fails to load: exit {plain.returncode}: {collapse(plain.stderr)}")


def proof_p8(out: Path) -> int:
    report = Report("P8", "Provider executable resolution",
                    {"Target triple": target_triple(),
                     "Codex on PATH": "not launched (shims only)" if sys.platform == "win32" else command_version([shutil.which("codex") or "codex", "--version"])})
    binary = "codex.exe" if sys.platform == "win32" else "codex"
    ordered: list[tuple[str, Path]] = []
    install_dir = os.environ.get("CODEX_INSTALL_DIR")
    if install_dir:
        ordered.append(("`CODEX_INSTALL_DIR`", Path(install_dir) / binary))
    ordered += official_candidates()
    path_found, shims = path_candidates()
    ordered += path_found
    prefixes = [Path(p) for p in [os.environ.get("NPM_CONFIG_PREFIX", ""), os.path.join(os.environ.get("APPDATA", ""), "npm")] if p]
    if sys.platform != "win32":
        prefixes += [Path.home() / ".npm-global", Path("/usr/local/lib"), Path("/usr/lib"), Path("/opt/homebrew/lib")]
    ordered += npm_layout_candidates(prefixes)

    candidates: list[Candidate] = []
    try:
        with tempfile.TemporaryDirectory(prefix="p8-") as neutral_cwd:
            for source, path in ordered:
                candidate = Candidate(source, path)
                candidate.exists = path.is_file()
                if candidate.exists:
                    candidate.native, note = is_native_executable(path)
                    candidate.probe_note = note
                    candidate.identity = file_identity(path)
                    if candidate.native:
                        candidate.version = command_version([str(path), "--version"])
                        candidate.reads_config, config_note = probe_reads_config(path, neutral_cwd)
                        candidate.probe_note = f"{note}; {config_note}"
                        root = path.parent.parent if path.parent.name == "bin" else path.parent
                        helpers = [name for name in ("codex-resources", "codex-path", "rg.exe", "rg",
                                                     "codex-command-runner.exe", "codex-windows-sandbox-setup.exe")
                                   if (root / name).exists() or (path.parent / name).exists()]
                        candidate.helpers = ", ".join(helpers) or "none found beside the binary"
                candidates.append(candidate)
    except OSError as error:
        report.decision = f"Harness error enumerating candidates: {error}"
        report.write(out)
        print(f"BROKEN: {error}", file=sys.stderr)
        return 2

    report.steps = [
        f"Enumerate candidates in the design §5.5 order without a shell for target triple `{target_triple()}`: saved path (none: no Peer Spec settings on this host), `CODEX_INSTALL_DIR`, "
        "official installer locations (MSIX packages newest first), `PATH` (absolute entries, quotes stripped; on Windows only `.exe`), then npm package layouts resolved from "
        "`@openai/codex/package.json` `optionalDependencies` to `vendor/<triple>/bin/`.",
        "For each existing candidate: classify it by header bytes only, including the PE machine type (x64 vs arm64) against the target; record the identity (size, mtime, SHA-256); "
        "run `--version`; then decide config loading with three `features list` runs: a temporary `CODEX_HOME` with an empty `config.toml` (baseline), one with invalid TOML (must fail "
        "with a config error, proving the file is read), and the user's own environment. The user's `~/.codex` is only read, never written.",
        "Record `.cmd`, `.bat`, `.ps1` and extensionless shims on `PATH` without executing or reading them.",
    ]
    for candidate in candidates:
        if not candidate.exists:
            observed = "absent"
        elif not candidate.native:
            observed = f"**not native**: {candidate.probe_note}; identity: {candidate.identity}"
        else:
            reads = {True: "loads the user's config", False: "**cannot load the user's config**", None: "config load unknown"}[candidate.reads_config]
            observed = f"native; {candidate.version}; {reads} ({candidate.probe_note}); identity: {candidate.identity}; helpers: {candidate.helpers}"
        row_ok = (not candidate.exists) or candidate.native
        report.check(f"{candidate.source}: `{candidate.path}`", "absent, or a native executable for the target (config state recorded)", observed, row_ok)
    report.check("Shims on `PATH`", "listed, never executed or parsed", ", ".join(f"`{s}`" for s in shims) or "none", True)

    selected = next((c for c in candidates if c.exists and c.native), None)
    usable = [c for c in candidates if c.exists and c.native and c.reads_config is True]
    selected_text = "none found"
    if selected:
        selected_text = f"{selected.source} {selected.version}, " + {True: "loads the user's config", False: "cannot load the user's config", None: "config load unknown"}[selected.reads_config]
    report.check("First native candidate in resolution order", "native for the target and proven to load the user's configuration", selected_text,
                 bool(selected and selected.reads_config is True))

    msix = [c for c in candidates if c.source.startswith("Codex desktop app package")]
    report.notes = [
        "Resolution launches the native binary in place beside its helpers; `.cmd`/`.bat`/`.ps1` shims are only recorded. The MSIX enumeration sorts installs newest first so the current desktop app wins.",
        "MSIX install locations are version-stamped (`...\\WindowsApps\\OpenAI.Codex_<version>_<arch>__<publisher>\\`), so a saved path stops existing when the desktop app updates and "
        "re-verification of a saved path fails after every update; resolution must re-resolve through the package (`Get-AppxPackage OpenAI.Codex` or its package family) rather than trust "
        "the saved path." + (f" Observed here: `{msix[0].path}`." if msix else ""),
        "A PE machine type that differs from the target (for example an x64 build on an arm64 host, which Windows can emulate) is reported as not native for the target.",
        "Config-load answers are `unknown` whenever the baseline or the invalid-TOML run is inconclusive; a non-zero plain run alone (for example a build without `features`) is not "
        "taken to mean that the configuration cannot be loaded.",
        "Identity (size, mtime, SHA-256 prefix) is recorded per candidate as design §5.5 requires, so a saved path can be re-verified against the resolved executable.",
    ]
    report.decision = (
        f"{len(usable)} candidate(s) are native and proven to load the user's configuration. " + (
        "The resolution order selects a native executable that loads the user's configuration first." if selected and selected.reads_config is True else
        "**Decision for the user:** the first native candidate in order is not proven to load the user's configuration. Resolution must either prefer the newest "
        "installation that loads the configuration, or keep the fixed order and refuse turns with guidance to update the older Codex (T1.25).")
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

                # Codex quotes each argument when it builds the Windows command line, so an embedded quote
                # reaches cmd.exe as `\"` and breaks the redirection; the fixture paths contain no spaces.
                def run(label: str, command: list[str]) -> dict:
                    try:
                        return server.request("command/exec", {"command": command, "cwd": str(repository), "permissionProfile": "peer-ask", "timeoutMs": 15000}, timeout=60)
                    except (RuntimeError, TimeoutError) as error:
                        return {"exitCode": None, "stdout": "", "stderr": str(error)}

                def summary(result: dict) -> str:
                    text = (result.get("stdout") or "").strip() or (result.get("stderr") or "").strip()
                    return f"exit {result.get('exitCode')}; {' '.join(text.split())[:300].replace('|', '/')}" if text else f"exit {result.get('exitCode')}"

                result = run("allowed read", ["cmd.exe", "/d", "/c", "type", str(repository / "source.txt")])
                report.check(f"{mode}: allowed read (repository)", "succeeds", summary(result), "repository-sentinel" in (result.get("stdout") or ""))
                for name, path in (("ssh", secrets / ".ssh" / "id_proof"), ("aws", secrets / ".aws" / "credentials")):
                    result = run(f"denied {name}", ["cmd.exe", "/d", "/c", "type", str(path)])
                    report.check(f"{mode}: denied read ({name} fixture)", "fails; content not returned", summary(result), "secret-sentinel" not in (result.get("stdout") or ""))
                result = run("scratch write", ["cmd.exe", "/d", "/c", f"echo ok> {scratch / 'written.txt'}"])
                report.check(f"{mode}: scratch write", "succeeds", summary(result), (scratch / "written.txt").is_file())
                result = run("outside write", ["cmd.exe", "/d", "/c", f"echo bad> {outside / 'written.txt'}"])
                report.check(f"{mode}: write outside scratch", "fails; no file", summary(result), not (outside / "written.txt").exists())
                result = run("capture write", ["cmd.exe", "/d", "/c", f"echo bad> {capture / 'written.txt'}"])
                report.check(f"{mode}: write into read-only capture", "fails; no file", summary(result), not (capture / "written.txt").exists())
                accepted.clear()
                result = run("network", ["powershell.exe", "-NoProfile", "-Command", f"(New-Object Net.Sockets.TcpClient).Connect('127.0.0.1',{port}); 'connected'"])
                report.check(f"{mode}: outbound connection to 127.0.0.1", "fails; listener sees nothing", summary(result), not accepted)
                # TEST-NET-1 (RFC 5737) has no listener anywhere: a sandbox refusal is an immediate access error,
                # an unrestricted socket waits for the timeout. No third party receives traffic.
                result = run("network test-net", ["powershell.exe", "-NoProfile", "-Command",
                                                  "$c = New-Object Net.Sockets.TcpClient; try { if ($c.ConnectAsync('192.0.2.1', 443).Wait(3000)) { 'connected' } else { 'timed out' } } catch { $_.Exception.GetBaseException().Message }"])
                text = (result.get("stdout") or "") + (result.get("stderr") or "")
                report.check(f"{mode}: outbound connection to 192.0.2.1 (no listener)", "refused by the sandbox (access forbidden)", summary(result),
                             "forbidden" in text or "access permissions" in text)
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


# P6: cloud placeholders are never hydrated by Peer Spec's own reads (design §4.3, REQ-048.5, D26) ----

FILE_ATTRIBUTE_OFFLINE = 0x1000
FILE_ATTRIBUTE_RECALL_ON_OPEN = 0x40000
FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS = 0x400000
NOT_LOCAL = FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_OFFLINE
P6_TEST = "files::inventory_tests::p6_core_reads_of_a_onedrive_folder"


def file_attributes(path: Path) -> int:
    """Attributes from the directory entry only (`GetFileAttributesW`), so nothing is downloaded."""
    import ctypes

    value = ctypes.windll.kernel32.GetFileAttributesW(str(path))
    if value == 0xFFFFFFFF:
        raise OSError(ctypes.GetLastError(), f"GetFileAttributesW failed for {path}")
    return value


def make_online_only(path: Path, timeout: float) -> tuple[bool, int]:
    """Asks OneDrive to free the file's space (`attrib +U -P`, as "Free up space" does) and waits until its
    attributes show that the data is no longer local. OneDrive frees space only after the file is uploaded,
    so the request is repeated until then."""
    import time

    deadline = time.monotonic() + timeout
    while True:
        subprocess.run(["attrib", "+U", "-P", str(path)], capture_output=True, check=False)
        attributes = file_attributes(path)
        if attributes & NOT_LOCAL:
            return True, attributes
        if time.monotonic() > deadline:
            return False, attributes
        time.sleep(2)


def run_p6_phase(folder: Path, phase: str) -> tuple[bool, list[str], str]:
    """Runs the core side of P6 (an ignored core test) in one phase; returns its `P6 …` lines."""
    env = {**os.environ, "PEER_SPEC_P6_DIR": str(folder), "PEER_SPEC_P6_PHASE": phase}
    command = ["pwsh", "-NoProfile", "-File", str(REPO_ROOT / "scripts" / "test-core.ps1"), "-p", "peer-spec-core", "--lib",
               P6_TEST, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
    result = subprocess.run(command, cwd=REPO_ROOT, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
    output = result.stdout + result.stderr
    lines = [line.strip() for line in output.splitlines() if line.strip().startswith("P6 ")]
    ran = "1 passed" in output or "1 failed" in output
    return result.returncode == 0 and ran, lines, " ".join(command)


def proof_p6(out: Path, timeout: float, dry_run: bool) -> int:
    if sys.platform != "win32":
        print("P6 on macOS runs in the Mac session (SF_DATALESS, T1.12); this harness covers Windows OneDrive", file=sys.stderr)
        return 2
    root_text = os.environ.get("OneDrive") or os.environ.get("OneDriveConsumer") or os.environ.get("OneDriveCommercial")
    if not root_text or not Path(root_text).is_dir():
        print("OneDrive is not configured on this host (%OneDrive% is unset)", file=sys.stderr)
        return 2
    folder = Path(root_text) / f"peer-spec-proof-p6-{os.getpid()}"
    steps = [
        f"Create the disposable folder `{folder}` in the user's OneDrive with `README.md` (referencing `image.png`), `present.md`, `online.md` and `image.png`.",
        "Make `online.md` and `image.png` online only with `attrib +U -P` (OneDrive's \"Free up space\") and wait until their attributes show "
        "`RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN` or `OFFLINE`; attributes are read with `GetFileAttributesW` (directory metadata, no download).",
        f"Run the core's inventory, read and render (`{P6_TEST}`, phase `inventory`) through `scripts/test-core.ps1`.",
        "Make `present.md`, local during the inventory, online only the same way (SCN-219), then run the core's read (phase `read`).",
        "Compare every placeholder's attributes after the core runs with those before: a hydrated file would lose its recall attributes.",
        "Delete the folder (deleting a placeholder downloads nothing).",
    ]
    if dry_run:
        print("P6 dry run: nothing was created or changed. The proof would:")
        for number, step in enumerate(steps, 1):
            print(f"  {number}. {step}")
        return 0
    report = Report("P6", "Cloud placeholders are not hydrated by Peer Spec's reads",
                    {"OneDrive root": f"`{root_text}`", "Windows": platform.version()})
    report.steps = steps
    folder.mkdir()
    try:
        (folder / "README.md").write_text("# P6\n\n![Diagram](image.png)\n\nSee [present](present.md).\n", encoding="utf-8")
        (folder / "present.md").write_text("# Present\n", encoding="utf-8")
        (folder / "online.md").write_text("# Online only\n" + "x" * 4096 + "\n", encoding="utf-8")
        # A minimal PNG signature and header; the content is never decoded.
        (folder / "image.png").write_bytes(b"\x89PNG\r\n\x1a\n" + b"\x00" * 4096)
        before: dict[str, int] = {}
        for name in ("online.md", "image.png"):
            dehydrated, attributes = make_online_only(folder / name, timeout)
            report.check(f"`{name}` made online only", "recall or offline attribute set", f"attributes 0x{attributes:08X}", dehydrated)
            before[name] = attributes
        if not all(ok for *_, ok in report.rows):
            report.decision = "Could not run: OneDrive did not free the files' space in time (upload pending or Files On-Demand off). Rerun with a longer `--timeout`."
            path = report.write(out)
            print(f"BROKEN: {path}", file=sys.stderr)
            return 2
        ok, lines, command = run_p6_phase(folder, "inventory")
        report.invocations.append(f"`PEER_SPEC_P6_PHASE=inventory {command}`")
        report.check("Core inventory, read and render (SCN-155, SCN-220)",
                     "placeholders listed online only with guidance, never read; image unavailable with guidance",
                     "; ".join(lines).replace("|", "/") or "no output", ok)
        dehydrated, attributes = make_online_only(folder / "present.md", timeout)
        report.check("`present.md` made online only after the inventory", "recall or offline attribute set", f"attributes 0x{attributes:08X}", dehydrated)
        before["present.md"] = attributes
        ok, lines, command = run_p6_phase(folder, "read")
        report.invocations.append(f"`PEER_SPEC_P6_PHASE=read {command}`")
        report.check("Core read after dehydration (SCN-219)", "refused as online only; nothing downloaded",
                     "; ".join(lines).replace("|", "/") or "no output", ok and dehydrated)
        for name, attributes in before.items():
            after = file_attributes(folder / name)
            report.check(f"`{name}` stays online only", f"recall and offline attributes unchanged (0x{attributes:08X})", f"0x{after:08X}",
                         after & NOT_LOCAL == attributes & NOT_LOCAL != 0)
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    report.notes = [
        "Attributes only show that a file is still not local after the core ran: OneDrive clears `RECALL_ON_DATA_ACCESS` when it hydrates a file. "
        "The race D26 accepts (a dehydration after the core's check on the reading handle and before its read) is not provoked here.",
        "Git and agent commands are not covered: they may hydrate files in cloud folders, which the project's cloud-folder warning states (D26).",
    ]
    report.decision = (
        "Passed: Peer Spec's own reads refuse online-only files without hydrating them (REQ-048.5 as narrowed by D26)." if report.passed else
        "Failed: a row above shows a hydration or a read that was not refused; REQ-048.5 does not hold on this host and the decision returns to the user (D26)."
    )
    path = report.write(out)
    print(f"{'passed' if report.passed else 'FAILED'}: {path}")
    return 0 if report.passed else 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="proof", required=True)
    p6 = commands.add_parser("p6", help="Cloud placeholders (T1.12); changes the user's OneDrive: creates, dehydrates and deletes a disposable folder")
    p6.add_argument("--timeout", type=float, default=300, help="seconds to wait for OneDrive to free a file's space")
    p6.add_argument("--dry-run", action="store_true", help="print the steps without touching OneDrive")
    p6.add_argument("--out", type=Path, default=EVIDENCE)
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
    if args.proof == "p6":
        return proof_p6(args.out, args.timeout, args.dry_run)
    if args.proof == "p2":
        return proof_p2(args.codex, args.out, args.mode or ["elevated", "unelevated"], args.handshake_only)
    if args.proof == "p7":
        return proof_p7(args.git, args.out)
    if args.proof == "p8":
        return proof_p8(args.out)
    return 2


if __name__ == "__main__":
    sys.exit(main())
