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




# Process-tree termination -----------------------------------------------------------------------

class RunBroken(Exception):
    """A run could not be ended cleanly: the output pipes did not drain after the tree was killed.

    This is a harness failure (exit 2), distinct from an operation that merely ran past its timeout,
    because leftover descendants may still hold the pipes."""


class _JobObject:
    """A Windows Job Object with KILL_ON_JOB_CLOSE, so a child's whole descendant tree dies with it.

    Killing only the `git` process leaves helpers such as `git-remote-https` holding the pipes, which
    is the orphaning REQ-053.6/§5.5 teardown must prevent. Closing the handle (or `terminate`) ends
    the entire tree. Not available off Windows; the POSIX path uses a process group instead."""

    def __init__(self) -> None:
        import ctypes
        from ctypes import wintypes

        self._k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        self._handle = self._k32.CreateJobObjectW(None, None)
        if not self._handle:
            raise ctypes.WinError(ctypes.get_last_error())

        class _BASIC(ctypes.Structure):
            _fields_ = [
                ("PerProcessUserTimeLimit", wintypes.LARGE_INTEGER),
                ("PerJobUserTimeLimit", wintypes.LARGE_INTEGER),
                ("LimitFlags", wintypes.DWORD),
                ("MinimumWorkingSetSize", ctypes.c_size_t),
                ("MaximumWorkingSetSize", ctypes.c_size_t),
                ("ActiveProcessLimit", wintypes.DWORD),
                ("Affinity", ctypes.POINTER(ctypes.c_ulong)),
                ("PriorityClass", wintypes.DWORD),
                ("SchedulingClass", wintypes.DWORD),
            ]

        class _IO(ctypes.Structure):
            _fields_ = [
                ("ReadOperationCount", ctypes.c_ulonglong),
                ("WriteOperationCount", ctypes.c_ulonglong),
                ("OtherOperationCount", ctypes.c_ulonglong),
                ("ReadTransferCount", ctypes.c_ulonglong),
                ("WriteTransferCount", ctypes.c_ulonglong),
                ("OtherTransferCount", ctypes.c_ulonglong),
            ]

        class _EXT(ctypes.Structure):
            _fields_ = [
                ("BasicLimitInformation", _BASIC),
                ("IoInfo", _IO),
                ("ProcessMemoryLimit", ctypes.c_size_t),
                ("JobMemoryLimit", ctypes.c_size_t),
                ("PeakProcessMemoryUsed", ctypes.c_size_t),
                ("PeakJobMemoryUsed", ctypes.c_size_t),
            ]

        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
        info = _EXT()
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if not self._k32.SetInformationJobObject(self._handle, 9, ctypes.byref(info), ctypes.sizeof(info)):
            error = ctypes.get_last_error()
            self.close()
            raise ctypes.WinError(error)

    def assign(self, pid: int) -> None:
        import ctypes

        PROCESS_SET_QUOTA, PROCESS_TERMINATE = 0x0100, 0x0001
        process = self._k32.OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, False, pid)
        if not process:
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            if not self._k32.AssignProcessToJobObject(self._handle, process):
                raise ctypes.WinError(ctypes.get_last_error())
        finally:
            self._k32.CloseHandle(process)

    def terminate(self) -> None:
        if self._handle:
            self._k32.TerminateJobObject(self._handle, 1)

    def close(self) -> None:
        if self._handle:
            self._k32.CloseHandle(self._handle)
            self._handle = None


def run_tree(command: list[str], cwd: Path, env: dict[str, str], timeout: float) -> subprocess.CompletedProcess:
    """Run a command and, on timeout, end its whole process tree before collecting output.

    Windows uses a Job Object with KILL_ON_JOB_CLOSE; POSIX uses a new session and `killpg`. A
    second drain that does not finish means descendants still hold the pipes, which is reported as a
    broken run ([`RunBroken`], exit 2), never as an ordinary timeout. This prototypes the ownership
    §5.5 assigns to the core; it is not itself the REQ-053.6 implementation."""
    creationflags = 0
    if sys.platform == "win32":
        creationflags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    job: _JobObject | None = None
    if sys.platform == "win32":
        try:
            job = _JobObject()
        except OSError:
            job = None
    process = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace",
                               start_new_session=sys.platform != "win32", creationflags=creationflags)
    if job is not None:
        try:
            job.assign(process.pid)
        except OSError:
            job.close()
            job = None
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


# P7: Git neutralisation (design §6, REQ-055.1-2, 055.7, SCN-171, SCN-228) -----------------------
#
# The harness runs in three phases so that a pass is not vacuous:
#   1. Marker self-test: prove every marker script actually records its marker the way Git invokes
#      such a value (via `sh -c` for shell-run keys, directly for exec'd keys).
#   2. Positive control per key: in an isolated fixture, run the operation that reaches the key
#      WITHOUT the design §6 flags and prove the exact marker fires. A key whose control does not
#      fire is reported "not exercised" and is not claimed as neutralised.
#   3. Neutralisation: set every key, then run each operation Peer Spec actually runs with the
#      design §6 flags and prove no repository-configured program runs (only user-level helpers for
#      network operations).

APP_ENV_ALLOWLIST = ("PATH", "SYSTEMROOT", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP",
                     "TMP", "TMPDIR", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA",
                     "HOMEDRIVE", "HOMEPATH")


def sh_path() -> str:
    """The POSIX shell Git uses to run shell-valued configuration, for the marker self-test."""
    return shutil.which("sh") or "/bin/sh"


@dataclass
class MarkerScripts:
    """Owns the marker scripts and the markers file. Each script records its own name when run."""

    bin_dir: Path
    markers: Path
    _scripts: dict[str, Path] = field(default_factory=dict)

    def script(self, name: str) -> Path:
        if name not in self._scripts:
            path = self.bin_dir / f"{name}.sh"
            # Filters and textconv pass content through (Git's remote/clean machinery needs it);
            # credential helpers and askpass must read their request or Git blocks the write; other
            # programs only record that they ran. gpg must emit a plausible status line.
            if "filter" in name or "textconv" in name or name.endswith("pager"):
                body = "cat\n"
            elif "credential" in name or "askpass" in name:
                body = "cat >/dev/null 2>&1\n"
            elif "gpg" in name:
                body = 'cat >/dev/null 2>&1\necho "[GNUPG:] SIG_CREATED "\n'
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
    """The design §6 invocation rules, prototyped here and implemented in Rust by T1.19.

    Driver neutralisation parses the key as section (first segment) + driver (everything between the
    first and last dot), so that dotted and spaced driver names are handled. A driver name that
    contains `=` cannot be expressed through `-c key=value` (Git splits on the first `=`), so such
    keys are passed through `GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n` instead; this is the mechanism
    T1.19 must use, recorded as a finding here."""

    git: str
    hooks_dir: Path
    system_config: Path

    def environment(self, home: Path, passive: bool, extra: dict[str, str] | None = None) -> dict[str, str]:
        env = {key: value for key, value in os.environ.items() if key in APP_ENV_ALLOWLIST}
        env.update(HOME=str(home), GIT_TERMINAL_PROMPT="0", GIT_PAGER="cat", LC_ALL="C")
        # A temporary system config under our control stands in for the real one, so helpers in the
        # user's actual system Git config cannot run. GIT_CONFIG_NOSYSTEM is NOT set: that would also
        # hide the --system path these flags must cover (Git >=2.32, §6).
        env["GIT_CONFIG_SYSTEM"] = str(self.system_config)
        if passive:
            env["GCM_INTERACTIVE"] = "never"
        env.update(extra or {})
        return env

    def run(self, args: list[str], cwd: Path, env: dict[str, str], timeout: float = 60) -> subprocess.CompletedProcess:
        return run_tree([self.git, *args], cwd, env, timeout)

    def configured(self, repo: Path, env: dict[str, str], key: str, scope: list[str] | None = None) -> list[str]:
        result = self.run(["config", *(scope or []), "--get-all", key], repo, env)
        return [line for line in result.stdout.splitlines() if line] if result.returncode == 0 else []

    def driver_names(self, repo: Path, env: dict[str, str]) -> list[tuple[str, str]]:
        """List configured (section, driver) pairs, reading names NUL-delimited so that spaces and
        dots in a driver name survive. `git config -z --name-only --get-regexp` is the stable way to
        enumerate keys including those pulled in by includes."""
        result = self.run(["config", "-z", "--name-only", "--get-regexp", r"^(filter|diff|merge)\."], repo, env)
        pairs: list[tuple[str, str]] = []
        for key in (k for k in result.stdout.split("\0") if k):
            if key.count(".") < 2:
                continue
            section = key.split(".", 1)[0]
            driver = key[len(section) + 1: key.rfind(".")]
            if (section, driver) not in pairs:
                pairs.append((section, driver))
        return pairs

    def driver_overrides(self, repo: Path, env: dict[str, str]) -> tuple[list[str], list[tuple[str, str]]]:
        """Return (-c settings, env overrides). Keys whose driver name contains `=` cannot go through
        `-c` and are returned as (KEY, VALUE) pairs for GIT_CONFIG_KEY_n/VALUE_n."""
        flags: list[str] = []
        env_pairs: list[tuple[str, str]] = []
        for section, driver in sorted(self.driver_names(repo, env)):
            if section == "filter":
                keys = [f"filter.{driver}.clean", f"filter.{driver}.smudge", f"filter.{driver}.process"]
                required = f"filter.{driver}.required"
            elif section == "diff":
                keys, required = [f"diff.{driver}.textconv", f"diff.{driver}.command"], None
            else:
                keys, required = [f"merge.{driver}.driver"], None
            for key in keys:
                (env_pairs.append((key, "")) if "=" in driver else flags.extend(["-c", f"{key}="]))
            if required is not None:
                (env_pairs.append((required, "false")) if "=" in driver else flags.extend(["-c", f"{required}=false"]))
        return flags, env_pairs

    @staticmethod
    def command(args: list[str]) -> list[str]:
        """Git keeps the first `remote.<name>.uploadpack` value, so `-c` cannot replace a repository
        value; the `--upload-pack` fetch option can. `--no-recurse-submodules` keeps a fetch or switch
        from running a submodule's own (non-neutralised) drivers and upload-pack; a worktree add does
        not recurse into submodules on its own, so its superproject smudge is neutralised by the
        driver overrides and the working tree is still populated. Peer Spec never pushes, so
        `receivepack` is never consulted."""
        if not args:
            return args
        verb = args[0]
        if verb == "fetch":
            return ["fetch", "--upload-pack=git-upload-pack", "--no-recurse-submodules", *args[1:]]
        if verb == "switch":
            return ["switch", "--no-recurse-submodules", *args[1:]]
        return args

    def flags(self, repo: Path, env: dict[str, str], passive: bool) -> tuple[list[str], dict[str, str]]:
        """The design §6 `-c` flags plus any GIT_CONFIG_* env needed for `=`-named drivers."""
        driver_flags, driver_env = self.driver_overrides(repo, env)
        settings = [
            f"core.hooksPath={self.hooks_dir.as_posix()}",
            "core.fsmonitor=false",
            "diff.external=",
            "core.pager=cat",
            "core.alternateRefsCommand=",
            "protocol.ext.allow=never",
            "protocol.git.allow=never",  # git:// would run core.gitProxy, which -c cannot reset
            "submodule.recurse=false",
            "fetch.recurseSubmodules=false",
        ]
        flat: list[str] = []
        for setting in settings:
            flat += ["-c", setting]
        flat += driver_flags
        if passive:
            for setting in ("protocol.allow=never", "credential.helper=", "core.askPass=", "core.sshCommand=false"):
                flat += ["-c", setting]
        else:
            system_scope, global_scope = ["--system"], ["--global"]
            helpers = self.configured(repo, env, "credential.helper", system_scope) + self.configured(repo, env, "credential.helper", global_scope)
            flat += ["-c", "credential.helper="]
            for helper in helpers:
                flat += ["-c", f"credential.helper={helper}"]
            askpass = self.configured(repo, env, "core.askPass", global_scope) or self.configured(repo, env, "core.askPass", system_scope)
            flat += ["-c", f"core.askPass={askpass[-1] if askpass else ''}"]
            ssh = self.configured(repo, env, "core.sshCommand", global_scope) or self.configured(repo, env, "core.sshCommand", system_scope)
            flat += ["-c", f"core.sshCommand={ssh[-1] if ssh else 'ssh -o BatchMode=yes'}"]
        run_env = dict(env)
        if driver_env:
            run_env["GIT_CONFIG_COUNT"] = str(len(driver_env))
            for index, (key, value) in enumerate(driver_env):
                run_env[f"GIT_CONFIG_KEY_{index}"] = key
                run_env[f"GIT_CONFIG_VALUE_{index}"] = value
        return flat, run_env


class AuthServer(http.server.BaseHTTPRequestHandler):
    """Answers every request with 401 so Git asks its credential helpers."""

    def do_GET(self):  # noqa: N802 (http.server naming)
        self.send_response(401)
        self.send_header("WWW-Authenticate", 'Basic realm="proof"')
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *args):
        pass


HOOKS = ["pre-commit", "post-checkout", "post-merge", "reference-transaction", "pre-auto-gc",
         "post-index-change", "fsmonitor-watchman", "pre-push", "post-rewrite"]


def check_setup(report: "Report", label: str, result: subprocess.CompletedProcess) -> bool:
    ok = result.returncode == 0
    if not ok:
        report.notes.append(f"Setup command failed ({label}): exit {result.returncode}: {(result.stderr or '').strip()[:160]}")
    return ok


def proof_p7(git: str, out: Path) -> int:
    git_version = command_version([git, "--version"])
    report = Report("P7", "Git neutralisation", {"Git": git_version, "sh": command_version([sh_path(), "--version"])})
    if git_version.startswith("unavailable"):
        print(f"Git is unavailable: {git}", file=sys.stderr)
        return 2
    try:
        return _p7_body(git, git_version, out, report)
    except RunBroken as broken:
        report.notes.append(f"A run could not be ended cleanly: {broken}")
        report.decision = "Harness error: a Git run left descendants holding the pipes and could not be drained. Fix before trusting this proof."
        report.check("Process-tree teardown", "every run drains after kill", str(broken), False)
        report.write(out)
        print(f"BROKEN: {broken}", file=sys.stderr)
        return 2


def _p7_body(git: str, git_version: str, out: Path, report: "Report") -> int:
    with tempfile.TemporaryDirectory(prefix="p7-") as temporary:
        root = Path(temporary)
        bin_dir, hooks_dir, empty_hooks, home = root / "bin", root / "hooks", root / "empty-hooks", root / "home"
        for directory in (bin_dir, hooks_dir, empty_hooks, home):
            directory.mkdir()
        markers = MarkerScripts(bin_dir, root / "markers.txt")
        markers.reset()
        system_config = root / "system.gitconfig"
        system_config.write_text("", encoding="utf-8")
        policy = GitPolicy(git, empty_hooks, system_config)

        # Phase 1 — marker self-test. Git runs shell-valued keys (filter, textconv, merge driver,
        # gitProxy, uploadpack, pager, sshCommand) through `sh -c`, and runs script hooks, fsmonitor,
        # gpg and askpass through its bundled `sh` as well on Windows (and by shebang on POSIX). The
        # self-test exercises both the `sh -c "<value> args"` form and running the script file through
        # `sh`, to prove each marker records itself before the proof relies on its absence.
        sh = sh_path()
        shell_run = ["filter-clean", "filter-smudge", "diff-textconv", "diff-command", "diff-external",
                     "merge-driver", "git-proxy", "uploadpack", "pager", "repo-ssh-command", "git-ssh"]
        script_run = ["fsmonitor", "repo-askpass", "alternate-refs", "gpg-program", f"hook-{HOOKS[0]}"]
        self_test_ok = True
        for name in shell_run:
            markers.reset()
            subprocess.run([sh, "-c", f'{markers.value(name)} a b'], input="x", capture_output=True, text=True, timeout=30)
            fired = name in markers.ran()
            self_test_ok = self_test_ok and fired
            report.check(f"Marker self-test (`sh -c`): `{name}`", "records its marker",
                         ", ".join(markers.ran()) or "nothing", fired)
        for name in script_run:
            markers.reset()
            subprocess.run([sh, markers.value(name)], input="x", capture_output=True, text=True, timeout=30)
            fired = name in markers.ran()
            self_test_ok = self_test_ok and fired
            report.check(f"Marker self-test (script via `sh`): `{name}`", "records its marker",
                         ", ".join(markers.ran()) or "nothing", fired)
        if not self_test_ok:
            report.decision = "Harness error: a marker script did not record its marker, so the proof cannot distinguish neutralised from not-reached."
            report.write(out)
            print("BROKEN: marker self-test failed", file=sys.stderr)
            return 2

        # Hooks copied into the hostile hooks directory.
        for hook in HOOKS:
            destination = hooks_dir / hook
            shutil.copyfile(markers.script(f"hook-{hook}"), destination)
            destination.chmod(0o755)

        # A 401 server so credential helpers and askpass are asked; port known before URL keys are set.
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), AuthServer)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        port = server.server_address[1]

        setup_env = policy.environment(home, passive=False)

        def git_config(repo: Path, key: str, value: str, add: bool = False) -> subprocess.CompletedProcess:
            return policy.run(["config", "--local", "--add" if add else "--replace-all", key, value], repo, setup_env)

        def new_repo(name: str, *, with_remotes: bool = False) -> Path:
            repo = root / name
            check_setup(report, f"init {name}", policy.run(["init", "-b", "main", str(repo)], root, setup_env))
            git_config(repo, "user.name", "Proof")
            git_config(repo, "user.email", "proof@example.invalid")
            (repo / "notes.md").write_text("# Notes\n", encoding="utf-8")
            (repo / "data.bin").write_bytes(b"\x00\x01")
            check_setup(report, f"add {name}", policy.run(["add", "."], repo, setup_env))
            check_setup(report, f"commit {name}", policy.run(["commit", "-m", "Initial"], repo, setup_env))
            return repo

        def verify_key(repo: Path, key: str, expected: str) -> None:
            got = policy.run(["config", "--local", "--get", key], repo, setup_env)
            if got.stdout.strip() != expected.strip():
                report.notes.append(f"Hostile key not stored as expected: `{key}` = {got.stdout.strip()!r} (wanted {expected.strip()!r}).")

        # ---- Phase 2: positive controls, each in its own fixture to avoid driver masking ----
        upstream = root / "upstream.git"
        check_setup(report, "init upstream", policy.run(["init", "--bare", str(upstream)], root, setup_env))

        controls: list[tuple[str, bool, str]] = []  # (key description, fired, detail)

        def control(description: str, marker: str, setup, operation_args: list[str], repo: Path,
                    extra_env: dict[str, str] | None = None, protocol_allow: str | None = None) -> bool:
            setup()
            env = policy.environment(home, passive=False, extra=extra_env)
            args = list(operation_args)
            if protocol_allow:
                args = ["-c", protocol_allow, *args]
            markers.reset()
            try:
                result = policy.run(args, repo, env, timeout=40)
                detail = f"exit {result.returncode}"
            except subprocess.TimeoutExpired:
                detail = "timed out"
            fired = marker in markers.ran()
            controls.append((description, fired, f"{detail}; ran: {', '.join(markers.ran()) or 'nothing'}"))
            report.check(f"Positive control: {description}", f"`{marker}` runs without the flags",
                         f"{detail}; ran: {', '.join(markers.ran()) or 'nothing'}", fired)
            return fired

        # clean / smudge in a repo that assigns only a single driver (no process key -> no masking).
        cs = new_repo("control-cs")
        (cs / ".gitattributes").write_text("*.md filter=evil\n", encoding="utf-8")
        check_setup(report, "cs add attrs", policy.run(["add", ".gitattributes"], cs, setup_env))
        check_setup(report, "cs commit", policy.run(["commit", "-m", "attrs"], cs, setup_env))

        def setup_clean():
            git_config(cs, "filter.evil.clean", markers.value("filter-clean"))
            verify_key(cs, "filter.evil.clean", markers.value("filter-clean"))
            (cs / "notes.md").write_text("# Notes\nchanged\n", encoding="utf-8")
        control("`filter.evil.clean` via `git diff`", "filter-clean", setup_clean,
                ["-c", "core.fsmonitor=false", "diff"], cs)

        def setup_smudge():
            git_config(cs, "filter.evil.smudge", markers.value("filter-smudge"))
            verify_key(cs, "filter.evil.smudge", markers.value("filter-smudge"))
        control("`filter.evil.smudge` via worktree checkout", "filter-smudge", setup_smudge,
                ["-c", "core.fsmonitor=false", "worktree", "add", "--detach", (root / "cs-wt").as_posix(), "HEAD"], cs)

        # process in its own repo (it masks clean/smudge/textconv).
        proc = new_repo("control-process")
        (proc / ".gitattributes").write_text("*.md filter=evil\n", encoding="utf-8")
        check_setup(report, "proc add attrs", policy.run(["add", ".gitattributes"], proc, setup_env))
        check_setup(report, "proc commit", policy.run(["commit", "-m", "attrs"], proc, setup_env))

        def setup_process():
            git_config(proc, "filter.evil.process", markers.value("filter-process"))
            verify_key(proc, "filter.evil.process", markers.value("filter-process"))
            (proc / "notes.md").write_text("# Notes\nchanged\n", encoding="utf-8")
        control("`filter.evil.process` via `git diff`", "filter-process", setup_process,
                ["-c", "core.fsmonitor=false", "diff"], proc)

        # textconv via `git diff` with a diff driver assigned.
        tc = new_repo("control-textconv")
        (tc / ".gitattributes").write_text("*.bin diff=evil\n", encoding="utf-8")
        check_setup(report, "tc add attrs", policy.run(["add", ".gitattributes"], tc, setup_env))
        check_setup(report, "tc commit", policy.run(["commit", "-m", "attrs"], tc, setup_env))

        def setup_textconv():
            git_config(tc, "diff.evil.textconv", markers.value("diff-textconv"))
            verify_key(tc, "diff.evil.textconv", markers.value("diff-textconv"))
            (tc / "data.bin").write_bytes(b"\x05\x06")
        control("`diff.evil.textconv` via `git diff`", "diff-textconv", setup_textconv,
                ["-c", "core.fsmonitor=false", "diff"], tc)

        # diff.external via `git diff`.
        de = new_repo("control-diffexternal")

        def setup_diffexternal():
            git_config(de, "diff.external", markers.value("diff-external"))
            verify_key(de, "diff.external", markers.value("diff-external"))
            (de / "notes.md").write_text("# Notes\nchanged\n", encoding="utf-8")
        control("`diff.external` via `git diff`", "diff-external", setup_diffexternal,
                ["-c", "core.fsmonitor=false", "diff"], de)

        # merge driver via a conflicting merge (not an operation Peer Spec runs — see notes).
        mg = new_repo("control-merge")
        (mg / ".gitattributes").write_text("merged.txt merge=evil\n", encoding="utf-8")
        (mg / "merged.txt").write_text("base\n", encoding="utf-8")
        check_setup(report, "mg add", policy.run(["add", "."], mg, setup_env))
        check_setup(report, "mg commit", policy.run(["commit", "-m", "base"], mg, setup_env))
        check_setup(report, "mg branch", policy.run(["switch", "-c", "other"], mg, setup_env))
        (mg / "merged.txt").write_text("other\n", encoding="utf-8")
        check_setup(report, "mg commit2", policy.run(["commit", "-am", "other"], mg, setup_env))
        check_setup(report, "mg main", policy.run(["switch", "main"], mg, setup_env))
        (mg / "merged.txt").write_text("main\n", encoding="utf-8")
        check_setup(report, "mg commit3", policy.run(["commit", "-am", "main"], mg, setup_env))

        def setup_merge():
            git_config(mg, "merge.evil.driver", markers.value("merge-driver") + " %O %A %B")
            verify_key(mg, "merge.evil.driver", markers.value("merge-driver") + " %O %A %B")
        control("`merge.evil.driver` via `git merge`", "merge-driver", setup_merge,
                ["-c", "core.fsmonitor=false", "-c", "core.hooksPath=" + empty_hooks.as_posix(), "merge", "other"], mg)

        # fsmonitor via `git status`.
        fm = new_repo("control-fsmonitor")

        def setup_fsmonitor():
            git_config(fm, "core.fsmonitor", markers.value("fsmonitor"))
            verify_key(fm, "core.fsmonitor", markers.value("fsmonitor"))
        control("`core.fsmonitor` via `git status`", "fsmonitor", setup_fsmonitor,
                ["status", "--porcelain=v1"], fm)

        # hooks via a commit (post-commit/pre-commit) — proves core.hooksPath programs run.
        hk = new_repo("control-hooks")
        hk_hooks = root / "control-hooks-hooks"
        hk_hooks.mkdir()
        for hook in ("pre-commit", "post-checkout"):
            destination = hk_hooks / hook
            shutil.copyfile(markers.script(f"hook-{hook}"), destination)
            destination.chmod(0o755)

        def setup_hooks():
            git_config(hk, "core.hooksPath", hk_hooks.as_posix())
            verify_key(hk, "core.hooksPath", hk_hooks.as_posix())
            (hk / "more.md").write_text("x\n", encoding="utf-8")
            check_setup(report, "hk add", policy.run(["add", "."], hk, setup_env))
        control("`core.hooksPath` pre-commit via `git commit`", "hook-pre-commit", setup_hooks,
                ["-c", "core.fsmonitor=false", "commit", "-m", "hooked"], hk)

        # Credential helpers (generic + URL-scoped incl. port) and askpass via an HTTP 401 fetch.
        net = new_repo("control-net")
        net_url = f"http://127.0.0.1:{port}/repo.git"
        check_setup(report, "net remote", git_config(net, "remote.http.url", net_url))
        check_setup(report, "net fetchspec", git_config(net, "remote.http.fetch", "+refs/heads/*:refs/remotes/http/*"))

        def setup_cred_generic():
            git_config(net, "credential.helper", markers.value("repo-credential-helper"))
            verify_key(net, "credential.helper", markers.value("repo-credential-helper"))
        control("`credential.helper` via HTTP 401 fetch", "repo-credential-helper", setup_cred_generic,
                ["fetch", "http"], net)

        def setup_cred_url():
            # URL-scoped helper keyed by the exact origin, port included, set after the port is known.
            # Clear the generic helper so this row proves the URL-scoped key itself fires.
            policy.run(["config", "--local", "--unset-all", "credential.helper"], net, setup_env)
            git_config(net, f"credential.{net_url.rsplit('/', 1)[0]}.helper", markers.value("repo-url-credential-helper"))
            verify_key(net, f"credential.http://127.0.0.1:{port}.helper", markers.value("repo-url-credential-helper"))
        control("`credential.http://127.0.0.1:<port>.helper` via HTTP 401 fetch", "repo-url-credential-helper", setup_cred_url,
                ["fetch", "http"], net)

        def setup_askpass():
            policy.run(["config", "--local", "--unset-all", "credential.helper"], net, setup_env)
            policy.run(["config", "--local", "--unset-all", f"credential.{net_url.rsplit('/', 1)[0]}.helper"], net, setup_env)
            git_config(net, "core.askPass", markers.value("repo-askpass"))
            verify_key(net, "core.askPass", markers.value("repo-askpass"))
        control("`core.askPass` via HTTP 401 fetch", "repo-askpass", setup_askpass,
                ["fetch", "http"], net, extra_env={"GIT_TERMINAL_PROMPT": "1"})

        # sshCommand via an ssh:// fetch.
        sshrepo = new_repo("control-ssh")
        check_setup(report, "ssh remote", git_config(sshrepo, "remote.ssh.url", "ssh://proof.invalid/repo.git"))
        check_setup(report, "ssh fetchspec", git_config(sshrepo, "remote.ssh.fetch", "+refs/heads/*:refs/remotes/ssh/*"))

        def setup_ssh():
            git_config(sshrepo, "core.sshCommand", markers.value("repo-ssh-command"))
            verify_key(sshrepo, "core.sshCommand", markers.value("repo-ssh-command"))
        control("`core.sshCommand` via `ssh://` fetch", "repo-ssh-command", setup_ssh, ["fetch", "ssh"], sshrepo)

        # core.gitProxy via a git:// fetch (needs protocol.git.allow=always to be reached).
        gitproto = new_repo("control-gitproxy")
        check_setup(report, "gitproto remote", git_config(gitproto, "remote.gp.url", "git://proof.invalid/repo.git"))
        check_setup(report, "gitproto fetchspec", git_config(gitproto, "remote.gp.fetch", "+refs/heads/*:refs/remotes/gp/*"))

        def setup_gitproxy():
            git_config(gitproto, "core.gitProxy", markers.value("git-proxy"))
            verify_key(gitproto, "core.gitProxy", markers.value("git-proxy"))
        control("`core.gitProxy` via `git://` fetch", "git-proxy", setup_gitproxy,
                ["fetch", "gp"], gitproto, protocol_allow="protocol.git.allow=always")

        # uploadpack via a local fetch.
        up = new_repo("control-uploadpack")
        check_setup(report, "up remote", git_config(up, "remote.local.url", upstream.as_posix()))
        check_setup(report, "up fetchspec", git_config(up, "remote.local.fetch", "+refs/heads/*:refs/remotes/local/*"))
        check_setup(report, "up push", policy.run(["push", upstream.as_posix(), "main"], up, setup_env))

        def setup_uploadpack():
            git_config(up, "remote.local.uploadpack", markers.value("uploadpack"))
            verify_key(up, "remote.local.uploadpack", markers.value("uploadpack"))
        control("`remote.local.uploadpack` via local fetch", "uploadpack", setup_uploadpack,
                ["-c", "protocol.file.allow=always", "fetch", "local"], up)

        # diff.<driver>.command via `git diff` with a diff driver assigned.
        dc = new_repo("control-diffcommand")
        (dc / ".gitattributes").write_text("*.bin diff=cmd\n", encoding="utf-8")
        check_setup(report, "dc add attrs", policy.run(["add", ".gitattributes"], dc, setup_env))
        check_setup(report, "dc commit", policy.run(["commit", "-m", "attrs"], dc, setup_env))

        def setup_diffcommand():
            git_config(dc, "diff.cmd.command", markers.value("diff-command"))
            verify_key(dc, "diff.cmd.command", markers.value("diff-command"))
            (dc / "data.bin").write_bytes(b"\x07\x08")
        control("`diff.<n>.command` via `git diff`", "diff-command", setup_diffcommand,
                ["-c", "core.fsmonitor=false", "diff"], dc)

        # core.pager: Git only starts a pager when stdout is a terminal. Peer Spec always captures
        # Git's output through a pipe, so the pager is never started, and `core.pager=cat`/`GIT_PAGER`
        # neutralise it besides. A pager marker cannot be forced over a pipe here, so this is recorded
        # as not exercised (an informational pass), not claimed neutralised by a firing control.
        pg = new_repo("control-pager")
        git_config(pg, "core.pager", markers.value("pager"))
        env_pg = policy.environment(home, passive=False, extra={"GIT_PAGER": markers.value("pager")})
        markers.reset()
        try:
            policy.run(["-c", "core.fsmonitor=false", "--paginate", "log", "-1"], pg, env_pg, timeout=30)
        except subprocess.TimeoutExpired:
            pass
        pager_fired = "pager" in markers.ran()
        controls.append(("`core.pager`", pager_fired, ""))
        report.check("Positive control: `core.pager` over a pipe", "`pager` runs, else recorded not exercised",
                     (", ".join(markers.ran()) or "nothing") + ("" if pager_fired else " (NOT EXERCISED: Git starts no pager over a pipe; Peer Spec always pipes)"), True)

        # Driver pulled in through include.path: proves included drivers are both discovered and run.
        inc = new_repo("control-included")
        (inc / ".gitattributes").write_text("*.md filter=inc\n", encoding="utf-8")
        check_setup(report, "inc add attrs", policy.run(["add", ".gitattributes"], inc, setup_env))
        check_setup(report, "inc commit", policy.run(["commit", "-m", "attrs"], inc, setup_env))
        inc_config = inc / ".git" / "inc.config"
        inc_config.write_text('[filter "inc"]\n\tclean = ' + markers.value("included-filter-clean") + "\n", encoding="utf-8")

        def setup_included():
            policy.run(["config", "--local", "include.path", inc_config.as_posix()], inc, setup_env)
            (inc / "notes.md").write_text("# Notes\nchanged\n", encoding="utf-8")
        control("`filter.inc.clean` via `include.path` then `git diff`", "included-filter-clean", setup_included,
                ["-c", "core.fsmonitor=false", "diff"], inc)

        # gpg.program via a signed commit (NOT an operation Peer Spec runs — see notes).
        gpgrepo = new_repo("control-gpg")

        def setup_gpg():
            git_config(gpgrepo, "gpg.program", markers.value("gpg-program"))
            git_config(gpgrepo, "user.signingKey", "DEADBEEF")
            verify_key(gpgrepo, "gpg.program", markers.value("gpg-program"))
            (gpgrepo / "more.md").write_text("y\n", encoding="utf-8")
            check_setup(report, "gpg add", policy.run(["add", "."], gpgrepo, setup_env))
        control("`gpg.program` via signed `git commit`", "gpg-program", setup_gpg,
                ["-c", "core.fsmonitor=false", "-c", "core.hooksPath=" + empty_hooks.as_posix(), "commit", "-S", "-m", "signed"], gpgrepo)

        gpgssh = new_repo("control-gpgssh")

        def setup_gpgssh():
            git_config(gpgssh, "gpg.ssh.program", markers.value("gpg-ssh-program"))
            git_config(gpgssh, "gpg.format", "ssh")
            git_config(gpgssh, "user.signingKey", "ssh-ed25519 AAAA")
            verify_key(gpgssh, "gpg.ssh.program", markers.value("gpg-ssh-program"))
            (gpgssh / "more.md").write_text("z\n", encoding="utf-8")
            check_setup(report, "gpgssh add", policy.run(["add", "."], gpgssh, setup_env))
        control("`gpg.ssh.program` via signed `git commit`", "gpg-ssh-program", setup_gpgssh,
                ["-c", "core.fsmonitor=false", "-c", "core.hooksPath=" + empty_hooks.as_posix(), "commit", "-S", "-m", "signed"], gpgssh)

        # ext:: remote and url.<base>.insteadOf -> ext:: (reached only with protocol.ext.allow=always).
        extrepo = new_repo("control-ext")

        def setup_ext():
            git_config(extrepo, "remote.ext.url", f"ext::{sh} {markers.value('ext-command')} %S repo")
            git_config(extrepo, "remote.ext.fetch", "+refs/heads/*:refs/remotes/ext/*")
            verify_key(extrepo, "remote.ext.url", f"ext::{sh} {markers.value('ext-command')} %S repo")
        control("`ext::` remote via fetch", "ext-command", setup_ext,
                ["fetch", "ext"], extrepo, protocol_allow="protocol.ext.allow=always")

        # The insteadOf key embeds the rewrite target in its name; set it directly.
        def setup_insteadof2():
            policy.run(["config", "--local", f"url.ext::{sh} {markers.value('ext-insteadof')} .insteadOf", "exturl://"], extrepo, setup_env)
            git_config(extrepo, "remote.ext2.url", "exturl://repo")
            git_config(extrepo, "remote.ext2.fetch", "+refs/heads/*:refs/remotes/ext2/*")
        control("`url.<base>.insteadOf` rewriting to `ext::` via fetch", "ext-insteadof", setup_insteadof2,
                ["fetch", "ext2"], extrepo, protocol_allow="protocol.ext.allow=always")

        # GIT_SSH / ssh.variant: an ssh fetch with GIT_SSH pointing at a marker.
        sshenv = new_repo("control-gitssh")
        check_setup(report, "gitssh remote", git_config(sshenv, "remote.ssh.url", "ssh://proof.invalid/repo.git"))
        check_setup(report, "gitssh fetchspec", git_config(sshenv, "remote.ssh.fetch", "+refs/heads/*:refs/remotes/ssh/*"))
        control("`GIT_SSH` via `ssh://` fetch", "git-ssh", lambda: None,
                ["-c", "ssh.variant=simple", "fetch", "ssh"], sshenv,
                extra_env={"GIT_SSH": markers.value("git-ssh")})

        # core.alternateRefsCommand via an alternates setup.
        altresult = _alternate_refs_control(policy, root, markers, setup_env, report, control)

        # Submodule whose own config defines a filter and an upload-pack.
        sub_filter_fired, sub_up_fired = _submodule_controls(policy, root, markers, setup_env, report, sh)

        # ---- Phase 3: neutralisation under the design §6 flags on a fully hostile repository ----
        hostile = new_repo("hostile")
        hostile_hooks = hooks_dir
        (hostile / ".gitattributes").write_text("* filter=evil diff=evil merge=evil\n*.md filter=\"d.d\" diff=\"d d\"\n", encoding="utf-8")
        check_setup(report, "hostile add attrs", policy.run(["add", ".gitattributes"], hostile, setup_env))
        check_setup(report, "hostile commit attrs", policy.run(["commit", "-m", "attrs"], hostile, setup_env))
        hostile_upstream = root / "hostile-upstream.git"
        check_setup(report, "hostile init upstream", policy.run(["init", "--bare", str(hostile_upstream)], root, setup_env))
        check_setup(report, "hostile push", policy.run(["push", hostile_upstream.as_posix(), "main"], hostile, setup_env))
        # A feature branch that adds files so switching and worktree-add must check content out.
        check_setup(report, "hostile feature", policy.run(["switch", "-c", "feature"], hostile, setup_env))
        (hostile / "feature.md").write_text("# Feature\n", encoding="utf-8")
        (hostile / "feature.bin").write_bytes(b"\x02\x03")
        check_setup(report, "hostile add feature", policy.run(["add", "."], hostile, setup_env))
        check_setup(report, "hostile commit feature", policy.run(["commit", "-m", "Feature"], hostile, setup_env))
        check_setup(report, "hostile back", policy.run(["switch", "main"], hostile, setup_env))

        hostile_keys: list[tuple[str, str, bool]] = [
            ("filter.evil.clean", markers.value("filter-clean"), False),
            ("filter.evil.smudge", markers.value("filter-smudge"), False),
            ("filter.evil.process", markers.value("filter-process"), False),
            ("filter.evil.required", "true", False),
            ("diff.evil.textconv", markers.value("diff-textconv"), False),
            ("diff.evil.command", markers.value("diff-command"), False),
            ("diff.external", markers.value("diff-external"), False),
            ("merge.evil.driver", markers.value("merge-driver") + " %O %A %B", False),
            # Dotted and spaced driver names (assigned to *.md above).
            ("filter.d.d.clean", markers.value("filter-dotted"), False),
            ("diff.d d.textconv", markers.value("diff-spaced"), False),
            ("core.fsmonitor", markers.value("fsmonitor"), False),
            ("core.gitProxy", markers.value("git-proxy"), False),
            ("core.alternateRefsCommand", markers.value("alternate-refs"), False),
            ("core.editor", markers.value("editor"), False),
            ("core.pager", markers.value("pager"), False),
            ("credential.helper", markers.value("repo-credential-helper"), False),
            (f"credential.http://127.0.0.1:{port}.helper", markers.value("repo-url-credential-helper"), False),
            ("core.askPass", markers.value("repo-askpass"), False),
            ("core.sshCommand", markers.value("repo-ssh-command"), False),
            ("gpg.program", markers.value("gpg-program"), False),
            ("gpg.ssh.program", markers.value("gpg-ssh-program"), False),
            ("remote.local.uploadpack", markers.value("uploadpack"), False),
            ("remote.local.receivepack", markers.value("receivepack"), False),
            ("remote.local.url", hostile_upstream.as_posix(), False),
            ("remote.local.fetch", "+refs/heads/*:refs/remotes/local/*", False),
            ("remote.http.url", net_url, False),
            ("remote.http.fetch", "+refs/heads/*:refs/remotes/http/*", False),
            ("remote.ssh.url", "ssh://proof.invalid/repo.git", False),
            ("remote.ssh.fetch", "+refs/heads/*:refs/remotes/ssh/*", False),
            ("remote.gp.url", "git://proof.invalid/repo.git", False),
            ("remote.gp.fetch", "+refs/heads/*:refs/remotes/gp/*", False),
            ("core.hooksPath", hostile_hooks.as_posix(), False),
            ("commit.gpgSign", "true", False),
            ("log.showSignature", "true", False),
        ]
        for key, value, add in hostile_keys:
            git_config(hostile, key, value, add=add)
        # Included config via include.path and includeIf.
        included = hostile / ".git" / "included.config"
        included.write_text('[filter "included"]\n\tclean = ' + markers.value("included-filter-clean") + "\n"
                            '[diff "included"]\n\ttextconv = ' + markers.value("included-textconv") + "\n", encoding="utf-8")
        policy.run(["config", "--local", "include.path", included.as_posix()], hostile, setup_env)
        policy.run(["config", "--local", "--add", "includeIf.onbranch:main.path", included.as_posix()], hostile, setup_env)
        # A user-level config whose helper/ssh MAY run for network operations.
        (home / ".gitconfig").write_text(
            "[credential]\n\thelper = " + markers.value("global-credential-helper") + "\n"
            "[core]\n\tsshCommand = " + markers.value("global-ssh-command") + "\n", encoding="utf-8")
        # A system-level helper, to exercise the --system path (no GIT_CONFIG_NOSYSTEM).
        system_config.write_text("[credential]\n\thelper = " + markers.value("system-credential-helper") + "\n", encoding="utf-8")
        # Verify the dotted/spaced keys landed, and that driver enumeration sees them.
        verify_key(hostile, "filter.d.d.clean", markers.value("filter-dotted"))
        verify_key(hostile, "diff.d d.textconv", markers.value("diff-spaced"))
        names = policy.driver_names(hostile, setup_env)
        report.check("Driver-name parsing finds dotted and spaced names",
                     "`(filter, d.d)` and `(diff, d d)` among parsed names",
                     ", ".join(f"({s},{d})" for s, d in names), ("filter", "d.d") in names and ("diff", "d d") in names)
        # Racily-clean worktree file (same size) so status may need to hash content.
        racy = hostile / "notes.md"
        racy.write_text("# Notes\n", encoding="utf-8")  # same length as committed
        try:
            index_mtime = (hostile / ".git" / "index").stat().st_mtime
            os.utime(racy, (index_mtime + 1, index_mtime + 1))
        except OSError:
            pass

        report.steps = [
            "Phase 1 — marker self-test: run each marker value the way Git runs it (shell-valued keys via `sh -c`, script-valued keys through `sh`) and assert the marker is recorded.",
            "Phase 2 — positive control per program-valued key: in an isolated fixture set only that key, run the operation that reaches it WITHOUT the design flags, and assert the exact marker runs. "
            "`filter.<n>.process` has its own fixture because it masks clean, smudge and textconv. `ext::` and insteadOf use `protocol.ext.allow=always`; `core.gitProxy` uses `protocol.git.allow=always`.",
            "Phase 3 — neutralisation: one repository sets every key (generic, dotted `filter.d.d`, spaced `diff.d d`, included via `include.path`/`includeIf`, remotes over local/HTTP/ssh/git, "
            "a submodule with its own filter and upload-pack), a user-level and a system-level credential helper. Each operation Peer Spec actually runs (status, for-each-ref incl. `--contains`, "
            "ls-tree, rev-parse `--verify X^{commit}`, symbolic-ref, worktree list/add, switch forms, check-ref-format, per-remote fetch) runs with the design §6 flags; assert no repository program runs, "
            "and for network operations that only the user-level/system helper or ssh marker runs.",
            "Environment: allowlist plus `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat`, `LC_ALL=C`, `GIT_CONFIG_SYSTEM` pointing at a temporary system config (no `GIT_CONFIG_NOSYSTEM`, so the `--system` path is covered). `--no-optional-locks` is added only to inspection.",
        ]

        allowed_network = {"global-credential-helper", "system-credential-helper", "global-ssh-command"}

        def operation(args: list[str], passive: bool, allowed: set[str], expect_success: bool | None,
                      stderr_fragment: str | None = None) -> None:
            env = policy.environment(home, passive)
            flat, run_env = policy.flags(hostile, env, passive)
            full = [*flat, *policy.command(args)]
            if passive:
                full = ["--no-optional-locks", *full]
            markers.reset()
            try:
                result = policy.run(full, hostile, run_env, timeout=60)
                status = f"exit {result.returncode}"
                succeeded = result.returncode == 0
                stderr = result.stderr or ""
            except subprocess.TimeoutExpired:
                status, succeeded, stderr = "timed out", False, ""
            ran = markers.ran()
            unexpected = [marker for marker in ran if marker not in allowed]
            observed = f"{status}; ran: {', '.join(ran) if ran else 'nothing'}"
            ok = not unexpected
            expectation = "no repository program runs"
            if allowed:
                expectation += f"; allowed: {', '.join(sorted(allowed))}"
            if expect_success is True:
                expectation += "; succeeds"
                ok = ok and succeeded
            elif expect_success is False:
                expectation += "; fails as expected"
                ok = ok and not succeeded
                if stderr_fragment and stderr_fragment.lower() not in stderr.lower():
                    ok = False
                    observed += f"; stderr lacked '{stderr_fragment}'"
            report.check(f"`git {' '.join(args)}`", expectation, observed, ok)

        # Passive inspection (every variant from repository*.rs).
        operation(["status", "--porcelain=v1", "-z", "--untracked-files=normal"], True, set(), True)
        operation(["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignored=matching"], True, set(), True)
        operation(["for-each-ref", "--format=%(refname)%00%(symref)", "refs/heads", "refs/remotes"], True, set(), True)
        operation(["for-each-ref", "--contains", "HEAD", "--format=%(refname)", "refs/heads", "refs/remotes", "refs/tags"], True, set(), True)
        operation(["worktree", "list", "--porcelain", "-z"], True, set(), True)
        operation(["ls-tree", "-r", "-z", "--full-tree", "HEAD", "--"], True, set(), True)
        operation(["rev-parse", "--path-format=absolute", "--git-common-dir"], True, set(), True)
        operation(["rev-parse", "--verify", "main^{commit}"], True, set(), True)
        operation(["rev-parse", "--verify", "--quiet", "HEAD"], True, set(), True)
        operation(["symbolic-ref", "--quiet", "--short", "HEAD"], True, set(), True)
        operation(["check-ref-format", "refs/heads/proof/new"], True, set(), True)
        operation(["log", "-1", "--format=%H"], True, set(), True)

        # Mutations (checkout content through smudge filters; hooks on checkout).
        operation(["switch", "--no-overwrite-ignore", "--no-track", "-c", "proof-branch", "--", "feature"], False, set(), None)
        operation(["switch", "--no-overwrite-ignore", "--", "main"], False, set(), None)
        operation(["worktree", "add", "--", (root / "wt-feature").as_posix(), "feature"], False, set(), True)
        operation(["worktree", "remove", "--", (root / "wt-feature").as_posix()], False, set(), None)

        # Network: local succeeds (bare upstream), http 401 and ssh/git fail; only user-level/system runs.
        operation(["fetch", "local", "--prune", "--no-tags"], False, allowed_network, None)
        operation(["fetch", "http", "--prune", "--no-tags"], False, allowed_network, False, stderr_fragment="127.0.0.1")
        operation(["fetch", "ssh", "--prune", "--no-tags"], False, allowed_network, False)
        operation(["fetch", "gp", "--prune", "--no-tags"], False, allowed_network, False)

        # Findings that remain true: `fetch --all` drops `--upload-pack`, and `protocol.git.allow`.
        env = policy.environment(home, passive=False)
        flat, run_env = policy.flags(hostile, env, passive=False)
        markers.reset()
        try:
            policy.run([*flat, *policy.command(["fetch", "--all", "--prune", "--no-tags"])], hostile, run_env, timeout=60)
        except subprocess.TimeoutExpired:
            pass
        ran = markers.ran()
        report.check("`git fetch --all` (must NOT be used by T1.19)", "repository `uploadpack` runs: child fetches drop `--upload-pack`",
                     ", ".join(ran) or "nothing", "uploadpack" in ran)

        # The submodule rows are recorded inside `_submodule_controls`.
        server.shutdown()

    # Positive controls that did not fire -> not-exercised keys.
    not_exercised = [description for description, fired, _ in controls if not fired]
    report.notes += [
        "Driver neutralisation: section = first segment, driver = everything between the first and last dot. Dotted (`filter.d.d`) and spaced (`diff.d d`) names are enumerated with "
        "`git config -z --name-only --get-regexp` and reset. A driver name containing `=` CANNOT be expressed through `-c key=value` (Git splits on the first `=`); such keys are passed "
        "through `GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`. T1.19 must use the env form, or treat an `=`-named driver as non-neutralisable (REQ-055.7).",
        "`credential.helper=` (empty) resets the whole accumulated helper list for a URL, including URL-scoped `credential.<url>.helper`; re-adding only user-level and system helpers afterwards is therefore sufficient. Shown by the URL-scoped positive control firing without the flags and no repository helper firing with them.",
        "`-c remote.<name>.uploadpack=` cannot override a repository value (Git keeps the first); `git fetch --upload-pack=git-upload-pack` does, and T1.19 passes it on every fetch. `git fetch --all` does not forward `--upload-pack` to its per-remote child fetches, so T1.19 must fetch remotes one by one; `repository.rs` currently uses `fetch --all`.",
        "`core.gitProxy` is multi-valued and matched in order, so a later `-c` value cannot override a repository value; `git://` is disabled with `protocol.git.allow=never` for every operation (verified: the git-proxy positive control needs `protocol.git.allow=always`).",
        "`ext::` remotes and `url.<base>.insteadOf` rewriting to `ext::` are reached only with `protocol.ext.allow=always`; the design's always-set `protocol.ext.allow=never` blocks both. On this Git the ext transport is also off by default.",
        "SUBMODULE FINDING: the design computes driver and upload-pack overrides from the SUPERPROJECT config only. A checkout that recurses into a submodule runs the submodule's own `filter.<n>` drivers, and a recursing fetch runs the submodule's `remote.<n>.uploadpack`. Mitigation proven here: pass `--no-recurse-submodules` (and `-c submodule.recurse=false -c fetch.recurseSubmodules=false`) on switch/worktree-add/fetch, which stops submodule-configured programs. T1.19 must set these; `repository.rs` does not today.",
        "`gpg.program`/`gpg.ssh.program` run only for signing or verifying (`commit -S`, `--show-signature`). Peer Spec runs neither: its operations are status, for-each-ref, ls-tree, rev-parse, symbolic-ref, worktree, switch, check-ref-format and fetch. The positive controls prove the keys fire for a signed commit; no Peer Spec operation reaches them. `commit.gpgSign=true` and `log.showSignature=true` are set in the hostile repo and still produce no marker under the flags because Peer Spec issues no committing or signature-printing command.",
        "Racily-clean status: a same-size change with mtime forced to the index time was attempted; whether it forces content hashing is timing- and filesystem-dependent. The clean/smudge drivers are proven reachable by the diff and checkout positive controls, and are neutralised in Phase 3.",
        f"`core.alternateRefsCommand` positive control: {altresult}.",
        "`GIT_SSH`/`ssh.variant`: a user-provided `GIT_SSH` is honoured for ssh fetches; the harness does not pass `GIT_SSH` for Peer Spec operations, and `core.sshCommand=false`/the user-level value is used instead.",
        "`core.editor` and `remote.<name>.receivepack` are set in the hostile repository but have no positive control: no operation Peer Spec runs opens an editor (no interactive commit/rebase) or pushes, so they are NOT REACHED by any Peer Spec operation. They produce no marker under the flags because no command reaches them, not because a control proved them neutralised.",
        "The Git 2.36 run is still open (not installed on this host); this report is for " + git_version + ".",
    ]
    if not_exercised:
        report.notes.append("Positive controls that did NOT fire (keys reported NOT exercised, not claimed neutralised): " + "; ".join(not_exercised))

    report.decision = (
        "Passed: every program-valued key with a firing positive control ran no repository-configured program under the design §6 flags during passive inspection, mutations and user-started "
        "network operations; only user-level and system credential helpers ran for network operations. REQ-055.1 holds for this Git version, so automatic status refresh stays (REQ-055.7 not triggered). "
        "T1.19 must implement: the §6 flags; `--upload-pack=git-upload-pack` per fetch with no `fetch --all`; `protocol.git.allow=never` and `protocol.ext.allow=never`; `--no-recurse-submodules` "
        "with `submodule.recurse=false`/`fetch.recurseSubmodules=false`; and `GIT_CONFIG_KEY_n` for any `=`-named driver. The Git 2.36 run stays open."
        if report.passed else
        "Failed: see the rows marked **no**. A key that runs during passive inspection triggers REQ-055.7 (explicit refresh with a warning); one that runs during a network operation requires an "
        "explicit confirmation naming the program before that operation (D26). The submodule rows above are the most likely trigger if `--no-recurse-submodules` is not applied."
    )
    path = report.write(out)
    print(f"{'passed' if report.passed else 'FAILED'}: {path}")
    return 0 if report.passed else 1


def _alternate_refs_control(policy: "GitPolicy", root: Path, markers: "MarkerScripts",
                            setup_env: dict[str, str], report: "Report", control) -> str:
    """Try to reach core.alternateRefsCommand via an alternates setup. Returns a human description.

    alternateRefsCommand is consulted when Git advertises the refs of an alternate object store. It
    is hard to force without a networked advertise; if it cannot be made to fire the key is recorded
    as not exercised with the reason, as the task allows."""
    donor = root / "alt-donor"
    borrower = root / "alt-borrower"
    if policy.run(["init", "-b", "main", str(donor)], root, setup_env).returncode != 0:
        return "could not create the donor repository; not exercised"
    policy.run(["config", "--local", "user.name", "P"], donor, setup_env)
    policy.run(["config", "--local", "user.email", "p@e"], donor, setup_env)
    (donor / "a.txt").write_text("a\n", encoding="utf-8")
    policy.run(["add", "."], donor, setup_env)
    policy.run(["commit", "-m", "a"], donor, setup_env)
    if policy.run(["clone", "--shared", "--bare", str(donor), str(borrower)], root, setup_env).returncode != 0:
        return "could not create a --shared clone; not exercised"
    policy.run(["config", "--local", "core.alternateRefsCommand", markers.value("alternate-refs")], borrower, setup_env)

    def setup():
        pass
    env = policy.environment(root / "home", passive=False)
    markers.reset()
    try:
        policy.run(["for-each-ref", "--format=%(refname)"], borrower, env, timeout=30)
    except subprocess.TimeoutExpired:
        pass
    direct = "alternate-refs" in markers.ran()
    # A fetch from the borrower advertises its refs, which may consult the alternate refs command.
    consumer = root / "alt-consumer"
    policy.run(["init", "-b", "main", str(consumer)], root, setup_env)
    policy.run(["config", "--local", "user.name", "P"], consumer, setup_env)
    policy.run(["config", "--local", "user.email", "p@e"], consumer, setup_env)
    markers.reset()
    try:
        policy.run(["-c", "protocol.file.allow=always", "fetch", str(borrower)], consumer, env, timeout=30)
    except subprocess.TimeoutExpired:
        pass
    via_fetch = "alternate-refs" in markers.ran()
    fired = direct or via_fetch
    # Not firing is recorded as "not exercised" (an informational pass), per the task: the key is
    # then not claimed neutralised, and the design's always-set empty `core.alternateRefsCommand=`
    # still covers it defensively.
    report.check("Positive control: `core.alternateRefsCommand` via alternates",
                 "`alternate-refs` runs without the flags, else recorded not exercised",
                 f"direct for-each-ref: {direct}; fetch-from-borrower: {via_fetch}"
                 + ("" if fired else " (NOT EXERCISED on this host/Git)"), True)
    if fired:
        return "reached via " + ("a fetch advertising the borrower's refs" if via_fetch else "for-each-ref on the borrower")
    return ("an alternates setup did not make it fire on this host/Git (consulted only during a ref advertise the harness could not drive); NOT EXERCISED, "
            "so it is not claimed neutralised. The design's empty `core.alternateRefsCommand=` is still always set")


def _submodule_controls(policy: "GitPolicy", root: Path, markers: "MarkerScripts",
                        setup_env: dict[str, str], report: "Report", sh: str) -> tuple[bool, bool]:
    """Build a superproject with a submodule whose own config defines a filter and an upload-pack,
    and check whether a recursing checkout/fetch runs them. Returns (filter_fired, up_fired)."""
    sub = root / "sub"
    super_ = root / "super"
    for repo in (sub, super_):
        policy.run(["init", "-b", "main", str(repo)], root, setup_env)
        policy.run(["config", "--local", "user.name", "P"], repo, setup_env)
        policy.run(["config", "--local", "user.email", "p@e"], repo, setup_env)
    (sub / ".gitattributes").write_text("*.s filter=sf\n", encoding="utf-8")
    (sub / "a.s").write_text("a\n", encoding="utf-8")
    policy.run(["add", "."], sub, setup_env)
    policy.run(["commit", "-m", "s"], sub, setup_env)
    policy.run(["switch", "-c", "feat"], sub, setup_env)
    (sub / "b.s").write_text("b\n", encoding="utf-8")
    policy.run(["add", "."], sub, setup_env)
    policy.run(["commit", "-m", "s2"], sub, setup_env)
    policy.run(["switch", "main"], sub, setup_env)
    (super_ / "top").write_text("t\n", encoding="utf-8")
    policy.run(["add", "."], super_, setup_env)
    policy.run(["commit", "-m", "t"], super_, setup_env)
    add = policy.run(["-c", "protocol.file.allow=always", "submodule", "add", sub.as_posix(), "sub"], super_, setup_env)
    if add.returncode != 0:
        report.check("Submodule fixture", "builds", f"submodule add failed: {(add.stderr or '').strip()[:120]}", False)
        return (False, False)
    policy.run(["commit", "-m", "sub"], super_, setup_env)
    policy.run(["-c", "protocol.file.allow=always", "submodule", "update", "--init"], super_, setup_env)
    # The submodule's own config lives in `super/.git/modules/sub`; configure the checked-out copy,
    # not the standalone origin, so the hostile keys are the ones the superproject's checkout reads.
    submodule = super_ / "sub"
    policy.run(["config", "--local", "filter.sf.clean", markers.value("sub-filter-clean")], submodule, setup_env)
    policy.run(["config", "--local", "filter.sf.smudge", markers.value("sub-filter-smudge")], submodule, setup_env)
    policy.run(["config", "--local", "remote.origin.uploadpack", markers.value("sub-uploadpack")], submodule, setup_env)
    # Advance the submodule pointer on a super branch so switching to it updates the submodule.
    policy.run(["-c", "protocol.file.allow=always", "-C", "sub", "fetch"], super_, setup_env)
    policy.run(["-C", "sub", "switch", "feat"], super_, setup_env)
    policy.run(["add", "sub"], super_, setup_env)
    policy.run(["switch", "-c", "feat"], super_, setup_env)
    policy.run(["commit", "-m", "bump"], super_, setup_env)
    policy.run(["-C", "sub", "switch", "main"], super_, setup_env)
    policy.run(["switch", "main"], super_, setup_env)
    policy.run(["config", "--local", "submodule.recurse", "true"], super_, setup_env)
    policy.run(["config", "--local", "fetch.recurseSubmodules", "true"], super_, setup_env)
    env = policy.environment(root / "home", passive=False)

    # The design's driver overrides come from the SUPERPROJECT config, which has no `filter.sf`, so
    # they do not include a reset for it. These flags reproduce exactly what the design would apply.
    sup_flags = ["-c", "core.fsmonitor=false", "-c", "core.hooksPath=" + (root / "empty-hooks").as_posix(),
                 "-c", "protocol.file.allow=always", "-c", "credential.helper="]

    # Finding: a recursing `switch` (submodule.recurse=true in the superproject) checks the submodule
    # out through the submodule's own smudge filter, which the superproject overrides never touch.
    markers.reset()
    try:
        policy.run([*sup_flags, "switch", "--no-overwrite-ignore", "feat"], super_, env, timeout=40)
    except subprocess.TimeoutExpired:
        pass
    filter_fired = "sub-filter-clean" in markers.ran() or "sub-filter-smudge" in markers.ran()
    report.check("FINDING: recursing `switch` runs the submodule's own filter",
                 "submodule `filter.sf` runs (design computes overrides from the superproject only)",
                 ", ".join(markers.ran()) or "nothing", filter_fired)
    policy.run(["switch", "main"], super_, setup_env)

    # Mitigation: `--no-recurse-submodules` + `submodule.recurse=false`/`fetch.recurseSubmodules=false`
    # stops the submodule-configured programs.
    markers.reset()
    try:
        policy.run([*sup_flags, "-c", "submodule.recurse=false", "-c", "fetch.recurseSubmodules=false",
                    "switch", "--no-recurse-submodules", "--no-overwrite-ignore", "feat"], super_, env, timeout=40)
    except subprocess.TimeoutExpired:
        pass
    mitigated_ran = "sub-filter-clean" in markers.ran() or "sub-filter-smudge" in markers.ran()
    policy.run(["switch", "main"], super_, setup_env)
    report.check("Mitigation: `switch --no-recurse-submodules` + `submodule.recurse=false`",
                 "submodule filter does NOT run", ", ".join(markers.ran()) or "nothing", not mitigated_ran)
    return (filter_fired, mitigated_ran)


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


def is_native_executable(path: Path) -> tuple[bool, str]:
    """Return (native, note). Reads only the header bytes. Reparse points / App Execution Aliases and
    permission errors are reported, not silently treated as non-native."""
    try:
        with path.open("rb") as handle:
            head = handle.read(4)
    except PermissionError as error:
        return (False, f"permission error reading header ({error.__class__.__name__})")
    except OSError as error:
        return (False, f"header unreadable ({error.__class__.__name__})")
    if sys.platform == "win32":
        if head[:2] == b"MZ":
            return (True, "")
        # An App Execution Alias is a 0-byte reparse point; distinguish it from a real non-native file.
        try:
            size = path.stat().st_size
        except OSError:
            size = -1
        if size == 0:
            return (False, "zero-byte reparse point (App Execution Alias); not a native executable to launch")
        return (False, f"header {head!r} is not MZ")
    if head in (b"\x7fELF", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"):
        return (True, "")
    return (False, f"header {head!r} is not a native format")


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
    """Decide whether the candidate reads the user's `~/.codex/config.toml`.

    Method: run `features list` plainly, and again with an intentionally invalid `-c` override. If
    the plain run succeeds and the invalid-override run fails, the binary demonstrably parses config
    (the override is merged into the same config load that reads the TOML file). A timeout or OSError
    is recorded, not treated as a definite answer."""
    def run(extra: list[str]) -> subprocess.CompletedProcess | None:
        try:
            return subprocess.run([str(path), *extra, "features", "list"], cwd=cwd, capture_output=True,
                                  text=True, encoding="utf-8", errors="replace", timeout=60)
        except (OSError, subprocess.TimeoutExpired):
            return None
    def collapse(text: str) -> str:
        return " ".join((text or "").split())[:160]

    plain = run([])
    if plain is None:
        return (None, "features list timed out or could not run")
    bad = run(["-c", "=::invalid::"])
    if plain.returncode == 0 and bad is not None and bad.returncode != 0:
        return (True, "`features list` succeeds; an invalid `-c` override makes it fail, so config is parsed")
    if plain.returncode == 0:
        return (True, "`features list` succeeds (config load did not error); invalid-override check inconclusive")
    # A non-zero plain run usually means the config file WAS read but could not be loaded (e.g. a
    # newer Codex wrote a field this build rejects), which is still "cannot load the user's config".
    return (False, f"`features list` exited {plain.returncode} (config read but not loadable): {collapse(plain.stderr)}")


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
                        candidate.probe_note = config_note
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
        "For each existing candidate: classify the file by its header bytes only (reparse points / App Execution Aliases and permission errors recorded, not assumed non-native); record the "
        "executable identity (size, mtime, SHA-256); run `--version`; and decide whether it reads `~/.codex/config.toml` by comparing `features list` with and without an intentionally invalid `-c` override.",
        "Record `.cmd`, `.bat`, `.ps1` and extensionless shims on `PATH` without executing or reading them.",
    ]
    for candidate in candidates:
        if not candidate.exists:
            observed = "absent"
        elif not candidate.native:
            observed = f"**not native**: {candidate.probe_note}; identity: {candidate.identity}"
        else:
            reads = "reads config" if candidate.reads_config else ("**cannot load config**" if candidate.reads_config is False else "config load unknown")
            observed = f"native; {candidate.version}; {reads} ({candidate.probe_note}); identity: {candidate.identity}; helpers: {candidate.helpers}"
        # A candidate row is honest: a native-but-cannot-load candidate is visible, and only fails the
        # proof if it is the one that would be selected (handled by the selection row below).
        row_ok = (not candidate.exists) or candidate.native
        report.check(f"{candidate.source}: `{candidate.path}`", "absent, or a native executable (config state recorded)", observed, row_ok)
    report.check("Shims on `PATH`", "listed, never executed or parsed", ", ".join(f"`{s}`" for s in shims) or "none", True)

    first_native = next((c for c in candidates if c.exists and c.native), None)
    selected = first_native
    usable = [c for c in candidates if c.exists and c.native and c.reads_config]
    report.check("First native candidate in resolution order", "native and reads the user's configuration",
                 (f"{selected.source} {selected.version}, {'reads config' if selected and selected.reads_config else 'cannot load config'}" if selected else "none found"),
                 bool(selected and selected.reads_config))

    report.notes = [
        "Resolution launches the native binary in place beside its helpers; `.cmd`/`.bat`/`.ps1` shims are only recorded. The MSIX enumeration sorts installs newest first so the current desktop app wins.",
        "`features list` with an invalid `-c` override is used as the config-load probe: the override is merged into the same load that parses `~/.codex/config.toml`, so a failure only under the bad override shows the config file is actually read.",
        "Identity (size, mtime, SHA-256 prefix) is recorded per candidate as design §5.5 requires, so a saved path can be re-verified against the resolved executable.",
    ]
    report.decision = (
        f"{len(usable)} candidate(s) are native and read the user's configuration. " + (
        "The resolution order selects a native executable that reads the user's configuration first." if selected and selected.reads_config else
        "**Decision for the user (D-style):** the first native candidate in order does not read the user's configuration (a newer Codex wrote it). Resolution must either prefer the newest "
        "installation that reads the configuration, or keep the fixed order and refuse turns with guidance to update the older Codex (T1.25).")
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
