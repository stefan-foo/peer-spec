# Proof P7 — Git neutralisation (D32/D33 kept protections) (windows)

| Field | Value |
|---|---|
| Proof | P7 |
| Date | 2026-10-05 11:01 UTC |
| Build commit | `a069db3bdc74987cd3bca9505d56ff79a40aef78` (`scripts/proof.py` matches this commit; 34 other uncommitted path(s) in the checkout) |
| Target | Windows 11 (10.0.26200), AMD64 |
| Git | git version 2.42.0.windows.2 |
| sh | GNU bash, version 5.2.15(1)-release (x86_64-pc-msys) |
| Observer | `scripts/proof.py` |
| Result | **Passed** |

## Steps

1. Phase 1: run each marker the way Git runs such a value (via `sh -c` or as a script) and require that it records itself.
2. Phase 2: one fixture per kept protection. The exact Peer Spec operation runs once WITHOUT the policy and must run the repository's marker (Control row), then under `GitPolicy` (Policy row): no repository program may run, and the system-scope LFS-style driver must still run.
3. Phase 3: one hostile fixture sets every kept key (process, dotted `d.d`, `=`-named `a=b` and `include.path` drivers, fsmonitor, hooks, pager, uploadpack, `git://` with `core.gitProxy`, `ext::`, and the repository's own `protocol.git.allow=always`/`protocol.ext.allow=always`) plus an HTTP remote. Every operation in `repository.rs` and `repository/deletion.rs` runs unflagged, then under the policy (fetch per remote: local, `git://`, `ext::`). Status runs move tracked files' mtime forward first so clean filters must run. An HTTP fixture server counts requests to show passive inspection makes no network connection.
4. Environment for every run (control and policy): allowlist plus `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat`, `LC_ALL=C`, `GIT_CONFIG_SYSTEM` = a temporary system config (no `GIT_CONFIG_NOSYSTEM`), `GCM_INTERACTIVE=never` for inspection; HOME is an empty temporary user config. Exact argv per row: Invocations.
5. Setup or configuration-read failures end the run with exit 2.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| Marker self-test: `filter-clean` | records its marker | filter-clean | yes |
| Marker self-test: `uploadpack` | records its marker | uploadpack | yes |
| Marker self-test: `git-proxy` | records its marker | git-proxy | yes |
| Marker self-test: `ext-command` | records its marker | ext-command | yes |
| Marker self-test: `fsmonitor` | records its marker | fsmonitor | yes |
| Marker self-test: `hook-post-checkout` | records its marker | hook-post-checkout | yes |
| #1 Control: `core.hooksPath` via `switch -- feature` | without the policy `hook-post-checkout` runs | exit 0; ran: hook-post-checkout, hook-post-index-change | yes |
| #2 Policy: `core.hooksPath` via `switch -- feature` | no repository program runs | exit 0; ran: nothing | yes |
| #3 Control: `core.hooksPath` via `switch --no-track -c` | without the policy `hook-reference-transaction` runs | exit 0; ran: hook-post-checkout, hook-post-index-change, hook-reference-transaction | yes |
| #4 Policy: `core.hooksPath` via `switch --no-track -c` | no repository program runs | exit 0; ran: nothing | yes |
| #5 Control: `core.fsmonitor` via `status` | without the policy `fsmonitor` runs | exit 0; ran: fsmonitor | yes |
| #6 Policy: `core.fsmonitor` via `status` | no repository program runs | exit 0; ran: nothing | yes |
| #7 Control: repository `filter.evil.clean` via `status` (mtime moved, same content) | without the policy `filter-clean` runs | exit 0; ran: filter-clean | yes |
| #8 Policy: repository `filter.evil.clean` via `status` (mtime moved, same content) | no repository program runs | exit 0; ran: nothing | yes |
| #9 Control: repository `filter.evil.process` via `status` (mtime moved, same content) | without the policy `filter-process` runs | exit 0; ran: filter-process | yes |
| #10 Policy: repository `filter.evil.process` via `status` (mtime moved, same content) | no repository program runs | exit 0; ran: nothing | yes |
| #11 Control: repository `filter.d.d.clean` via `status` (mtime moved, same content) | without the policy `filter-dotted` runs | exit 0; ran: filter-dotted | yes |
| #12 Policy: repository `filter.d.d.clean` via `status` (mtime moved, same content) | no repository program runs | exit 0; ran: nothing | yes |
| #13 Control: repository `filter.a=b.clean` via `status` (mtime moved, same content) | without the policy `filter-eq` runs | exit 0; ran: filter-eq | yes |
| #14 Policy: repository `filter.a=b.clean` via `status` (mtime moved, same content) | no repository program runs | exit 0; ran: nothing | yes |
| #15 Finding: `-c filter.a=b.clean=` does not reset `filter.a=b` | `filter-eq` still runs, so `GIT_CONFIG_KEY_n` is required | exit 0; ran: filter-eq | yes |
| #16 Control: repository `include.path` driver via `status` | without the policy `included-filter-clean` runs | exit 0; ran: included-filter-clean | yes |
| #17 Policy: repository `include.path` driver via `status` | no repository program runs | exit 0; ran: nothing | yes |
| #18 Control: repository `filter.<n>.smudge` via `worktree add --detach` | without the policy `filter-smudge` runs | exit 0; ran: filter-smudge | yes |
| #19 Policy: repository `filter.<n>.smudge` via `worktree add --detach` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #20 Control: system-scope (LFS-style) driver via `status` | without the policy `system-filter-clean` runs | exit 0; ran: system-filter-clean | yes |
| #21 Policy: system-scope (LFS-style) driver via `status` | no repository program runs; user-level `system-filter-clean` still runs | exit 0; ran: system-filter-clean | yes |
| #22 Control: system-scope (LFS-style) driver via `worktree add --detach` | without the policy `system-filter-smudge` runs | exit 0; ran: system-filter-smudge | yes |
| #23 Policy: system-scope (LFS-style) driver via `worktree add --detach` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #24 Control: `remote.<n>.uploadpack` via `fetch local` | without the policy `uploadpack` runs | exit 128; ran: uploadpack | yes |
| #25 Policy: `remote.<n>.uploadpack` via `fetch local` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #26 Finding: `fetch --all` with two remotes (must not be used) | `uploadpack` runs: per-remote child fetches drop `--upload-pack` | exit 1; ran: uploadpack | yes |
| #27 Control: submodule `remote.origin.uploadpack` via recursing `fetch origin` | without the policy `sub-uploadpack` runs | exit 1; ran: sub-uploadpack | yes |
| #28 Policy: submodule `remote.origin.uploadpack` via recursing `fetch origin` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #29 Control: `core.gitProxy` (repository also sets `protocol.git.allow=always`) via `fetch gp` | without the policy `git-proxy` runs | exit 128; ran: git-proxy | yes |
| #30 Policy: `core.gitProxy` (repository also sets `protocol.git.allow=always`) via `fetch gp` | no repository program runs; fails | exit 128; ran: nothing | yes |
| #31 Control: `ext::` remote (repository also sets `protocol.ext.allow=always`) via `fetch ext` | without the policy `ext-command` runs | exit 128; ran: ext-command | yes |
| #32 Policy: `ext::` remote (repository also sets `protocol.ext.allow=always`) via `fetch ext` | no repository program runs; fails | exit 128; ran: nothing | yes |
| #33 Control: `url.<base>.insteadOf` rewriting to `ext::` via `fetch ext2` | without the policy `ext-insteadof` runs | exit 128; ran: ext-insteadof | yes |
| #34 Policy: `url.<base>.insteadOf` rewriting to `ext::` via `fetch ext2` | no repository program runs; fails | exit 128; ran: nothing | yes |
| Repository driver enumeration on the hostile fixture | `evil`, `d.d`, `a=b`, `included` found; system `sysd` not reset | filter.evil, filter.d.d, filter.a=b, filter.included | yes |
| #35 Control: hostile: `status --porcelain=v1 -z --untracked-files=normal` (inspection) | without the policy `filter-dotted`, `filter-eq`, `filter-process`, `fsmonitor`, `included-filter-clean` runs | exit 0; ran: filter-dotted, filter-eq, filter-process, fsmonitor, hook-post-index-change, included-filter-clean, system-filter-clean | yes |
| #36 Policy: hostile: `status --porcelain=v1 -z --untracked-files=normal` (inspection) | no repository program runs; user-level `system-filter-clean` still runs; succeeds | exit 0; ran: system-filter-clean | yes |
| #37 Control: hostile: `status ... --untracked-files=all --ignored=matching` (delete guard) | without the policy `filter-dotted`, `filter-eq`, `filter-process`, `fsmonitor`, `included-filter-clean` runs | exit 0; ran: filter-dotted, filter-eq, filter-process, fsmonitor, hook-post-index-change, included-filter-clean, system-filter-clean | yes |
| #38 Policy: hostile: `status ... --untracked-files=all --ignored=matching` (delete guard) | no repository program runs; user-level `system-filter-clean` still runs; succeeds | exit 0; ran: system-filter-clean | yes |
| #39 Control: hostile: `for-each-ref --format=%(refname)%00%(symref)` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #40 Policy: hostile: `for-each-ref --format=%(refname)%00%(symref)` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #41 Control: hostile: `for-each-ref --contains HEAD` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #42 Policy: hostile: `for-each-ref --contains HEAD` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #43 Control: hostile: `worktree list --porcelain -z` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #44 Policy: hostile: `worktree list --porcelain -z` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #45 Control: hostile: `ls-tree -r -z --full-tree <head> -- docs/` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #46 Policy: hostile: `ls-tree -r -z --full-tree <head> -- docs/` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #47 Control: hostile: `rev-parse --path-format=absolute --git-common-dir` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #48 Policy: hostile: `rev-parse --path-format=absolute --git-common-dir` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #49 Control: hostile: `rev-parse --verify <ref>^{commit}` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #50 Policy: hostile: `rev-parse --verify <ref>^{commit}` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #51 Control: hostile: `rev-parse --verify --quiet HEAD` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #52 Policy: hostile: `rev-parse --verify --quiet HEAD` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #53 Control: hostile: `symbolic-ref --quiet --short HEAD` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #54 Policy: hostile: `symbolic-ref --quiet --short HEAD` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #55 Control: hostile: `check-ref-format refs/heads/<n>` | informational: what runs without the policy | exit 0; ran: nothing (no configured program reached even without the policy) | yes |
| #56 Policy: hostile: `check-ref-format refs/heads/<n>` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| Phase 3 passive operations: requests to the fixture's HTTP remote | none (inspection makes no network connection) | 0 request(s) | yes |
| #57 Control: `ls-remote http` without the policy (guard demonstration) | connects to the fixture's HTTP remote | exit 128; 1 request(s) | yes |
| #58 Policy: `ls-remote http` under the passive policy | no connection; fails with a protocol refusal | exit 128; 0 request(s); stderr: fatal: transport 'http' not allowed | yes |
| #59 Finding: `-c protocol.allow=never` alone, repository sets `protocol.http.allow=always` | connects: a per-protocol key outranks `protocol.allow`, so the policy also sets each `protocol.<name>.allow=never` | exit 128; 1 request(s) | yes |
| #60 Control: hostile: `switch --no-overwrite-ignore -- feature` | without the policy `filter-dotted-smudge`, `filter-eq-smudge`, `filter-process`, `hook-post-checkout`, `included-filter-smudge` runs | exit 0; ran: filter-dotted, filter-dotted-smudge, filter-eq, filter-eq-smudge, filter-process, fsmonitor, hook-post-checkout, hook-post-index-change, included-filter-clean, included-filter-smudge, system-filter-clean, system-filter-smudge | yes |
| #61 Policy: hostile: `switch --no-overwrite-ignore -- feature` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #62 Control: hostile: `switch --no-overwrite-ignore --no-track -c <n> -- refs/heads/feature` | without the policy `filter-dotted-smudge`, `filter-eq-smudge`, `filter-process`, `hook-post-checkout`, `hook-reference-transaction`, `included-filter-smudge` runs | exit 0; ran: filter-dotted-smudge, filter-eq-smudge, filter-process, fsmonitor, hook-post-checkout, hook-post-index-change, hook-reference-transaction, included-filter-smudge, system-filter-smudge | yes |
| #63 Policy: hostile: `switch --no-overwrite-ignore --no-track -c <n> -- refs/heads/feature` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #64 Control: hostile: `switch --no-overwrite-ignore --track -c <n> -- refs/remotes/local/rb` | without the policy `filter-dotted-smudge`, `filter-eq-smudge`, `filter-process`, `hook-post-checkout`, `hook-reference-transaction`, `included-filter-smudge` runs | exit 0; ran: filter-dotted-smudge, filter-eq-smudge, filter-process, fsmonitor, hook-post-checkout, hook-post-index-change, hook-reference-transaction, included-filter-smudge, system-filter-smudge | yes |
| #65 Policy: hostile: `switch --no-overwrite-ignore --track -c <n> -- refs/remotes/local/rb` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #66 Control: hostile: `worktree add -- <path> feature` | without the policy `filter-dotted-smudge`, `filter-eq-smudge`, `filter-process`, `hook-post-checkout`, `included-filter-smudge` runs | exit 0; ran: filter-dotted-smudge, filter-eq-smudge, filter-process, fsmonitor, hook-post-checkout, hook-post-index-change, hook-reference-transaction, included-filter-smudge, system-filter-smudge | yes |
| #67 Policy: hostile: `worktree add -- <path> feature` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #68 Control: hostile: `worktree add --detach -- <path> refs/heads/feature` | without the policy `filter-dotted-smudge`, `filter-eq-smudge`, `filter-process`, `hook-post-checkout`, `included-filter-smudge` runs | exit 0; ran: filter-dotted-smudge, filter-eq-smudge, filter-process, fsmonitor, hook-post-checkout, hook-post-index-change, hook-reference-transaction, included-filter-smudge, system-filter-smudge | yes |
| #69 Policy: hostile: `worktree add --detach -- <path> refs/heads/feature` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #70 Control: hostile: `worktree add --no-track -b <n> -- <path> refs/heads/feature` | without the policy `filter-dotted-smudge`, `filter-eq-smudge`, `filter-process`, `hook-post-checkout`, `hook-reference-transaction`, `included-filter-smudge` runs | exit 0; ran: filter-dotted-smudge, filter-eq-smudge, filter-process, fsmonitor, hook-post-checkout, hook-post-index-change, hook-reference-transaction, included-filter-smudge, system-filter-smudge | yes |
| #71 Policy: hostile: `worktree add --no-track -b <n> -- <path> refs/heads/feature` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #72 Control: hostile: `worktree add --track -b <n> -- <path> refs/remotes/local/rb2` | without the policy `filter-dotted-smudge`, `filter-eq-smudge`, `filter-process`, `hook-post-checkout`, `hook-reference-transaction`, `included-filter-smudge` runs | exit 0; ran: filter-dotted-smudge, filter-eq-smudge, filter-process, fsmonitor, hook-post-checkout, hook-post-index-change, hook-reference-transaction, included-filter-smudge, system-filter-smudge | yes |
| #73 Policy: hostile: `worktree add --track -b <n> -- <path> refs/remotes/local/rb2` | no repository program runs; user-level `system-filter-smudge` still runs; succeeds | exit 0; ran: system-filter-smudge | yes |
| #74 Control: hostile: `worktree remove -- <path>` (detached worktree) | informational: what runs without the policy | exit 0; ran: filter-dotted, fsmonitor, hook-post-index-change, system-filter-clean | yes |
| #75 Policy: hostile: `worktree remove -- <path>` (detached worktree) | no repository program runs; succeeds | exit 0; ran: system-filter-clean | yes |
| #76 Control: hostile: `fetch local --prune --no-tags` | without the policy `uploadpack` runs | exit 128; ran: fsmonitor, uploadpack | yes |
| #77 Policy: hostile: `fetch local --prune --no-tags` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| #78 Control: hostile: `fetch gp --prune --no-tags` (`git://`) | without the policy `git-proxy` runs | exit 128; ran: fsmonitor, git-proxy | yes |
| #79 Policy: hostile: `fetch gp --prune --no-tags` (`git://`) | no repository program runs; fails | exit 128; ran: nothing | yes |
| #80 Control: hostile: `fetch ext --prune --no-tags` (`ext::`) | without the policy `ext-command` runs | exit 128; ran: ext-command, fsmonitor | yes |
| #81 Policy: hostile: `fetch ext --prune --no-tags` (`ext::`) | no repository program runs; fails | exit 128; ran: nothing | yes |
| Process-tree ownership (harness) | each run created suspended and assigned to a kill-on-close Job Object; fallbacks recorded | assigned: 377; fallbacks: 0 | yes |
| Not reached by any Peer Spec operation: `diff.<n>.textconv`, `diff.<n>.command`, `diff.external` | no control (not claimed neutralised) | Peer Spec runs no diff, log -p or show | yes |
| Not reached by any Peer Spec operation: `merge.<n>.driver` | no control (not claimed neutralised) | Peer Spec never merges (switch without `-m`) | yes |
| Not reached by any Peer Spec operation: `gpg.program`, `gpg.ssh.program` | no control (not claimed neutralised) | Peer Spec never signs or verifies signatures | yes |
| Not reached by any Peer Spec operation: `core.editor` | no control (not claimed neutralised) | Peer Spec runs no interactive commit or rebase | yes |
| Not reached by any Peer Spec operation: `remote.<n>.receivepack` | no control (not claimed neutralised) | Peer Spec never pushes | yes |
| Not reached by any Peer Spec operation: `core.pager` | no control (not claimed neutralised) | Git starts no pager when stdout is a pipe; Peer Spec always pipes (`core.pager=cat` kept as a cheap default). Set in the hostile fixture; no row ran it | yes |
| Accepted per D32 (not tested further): a submodule's own filters during `status` | no mitigation | a submodule's own filters during `status` (dirty-submodule detection and the delete guard keep working) | yes |
| Accepted per D32 (not tested further): `includeIf` targets that apply only in another worktree or on another branch | no mitigation | `includeIf` targets that apply only in another worktree or on another branch (run by `worktree add`) | yes |
| Accepted per D32 (not tested further): repository-local `http.proxy`, `http.sslVerify` and `http.<url>.*` | no mitigation | repository-local `http.proxy`, `http.sslVerify` and `http.<url>.*` | yes |
| Accepted per D32 (not tested further): `core.alternateRefsCommand` | no mitigation | `core.alternateRefsCommand` (reached by fetch in a repository with alternates). `-c core.alternateRefsCommand=` is NOT kept: it does not unset the key but makes Git try to spawn an empty command, printing `error: cannot spawn` on every such fetch, which would pollute the progress stream and failure classification | yes |

## Notes

- Kept protections (D32) and how they are applied: see `GitPolicy`. Drivers are enumerated with `git config -z --show-scope --name-only --get-regexp '^(filter|diff|merge)\.'` and only `local`/`worktree` scope entries (repository includes report the including scope) are reset; section = first segment, driver = up to the last dot.
- A driver name containing `=` is selectable from `.gitattributes` (`filter=a=b`) and cannot be reset with `-c` (shown above); the policy passes it through `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`. Driver names with spaces cannot be selected from `.gitattributes`, so that case is moot.
- Authentication (D33): network operations use Git's normal resolution of credential helpers, `core.askPass` and `core.sshCommand` from every scope, including the repository's own; they are not tested here. Passive inspection makes no network connection and shows no prompts (`GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never`). A repository's own `protocol.<name>.allow=always` outranks `-c protocol.allow=never` (shown above), so the policy also sets `protocol.<name>.allow=never` for `file`, `http`, `https`, `ssh` and every `protocol.*.allow` key found in configuration.
- `fetch --all` honours `--upload-pack` with a single remote (fetched in-process) and drops it with two or more (one child fetch per remote, shown above); Peer Spec fetches each remote by name.
- Harness process ownership: on Windows each run is created suspended, assigned to a kill-on-close Job Object through `Popen`'s own handle, then resumed (`NtResumeProcess`; T1.17 should use `ResumeThread` on the primary thread). On POSIX the harness uses a new session and `killpg`; a descendant that calls `setsid()` escapes it (not exercised here).
- `--no-optional-locks` is a global option and must precede the subcommand (`git --no-optional-locks status`); `status --no-optional-locks` is rejected.
- A repository driver that reuses the name of a global/system driver (for example a local `filter.lfs.*`) is reset as a whole, which also disables the user's LFS for that repository.
- `--no-recurse-submodules` is applied to fetch only (D32). A repository with `submodule.recurse=true` makes `switch` recurse into submodules; their drivers then run during checkout (accepted with the D32 submodule item; not tested).
- Git for Windows also reads `%PROGRAMDATA%\Git\config`, which `GIT_CONFIG_SYSTEM` may not replace. On this host it is absent, so it did not affect the fixtures; not exercised.
- The Git 2.36 run is still open (not installed on this host); this report is for git version 2.42.0.windows.2.

## Decision

Passed: every kept D32 protection has a firing control on its own fixture and on the hostile fixture, and under `GitPolicy` no repository program ran for any operation Peer Spec issues, while the system-scope LFS-style driver still ran, and passive inspection made no network connection. REQ-055.1 as revised by D32/D33 holds on this Git version. The Git 2.36 run stays open.

## Invocations

The per-invocation command lines (about 80 lines of `git -c … ` output) were removed on 2026-10-16; `scripts/proof.py p7` regenerates them.
