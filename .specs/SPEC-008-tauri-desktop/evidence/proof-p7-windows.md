# Proof P7 — Git neutralisation (windows)

| Field | Value |
|---|---|
| Proof | P7 |
| Date | 2026-10-05 10:10 UTC |
| Build commit | `e24bc2631f8b58a666e66bf37b2d2bd3d0b8f9bc` (uncommitted changes present) |
| Target | Windows 11 (10.0.26200), AMD64 |
| Git | git version 2.42.0.windows.2 |
| sh | GNU bash, version 5.2.15(1)-release (x86_64-pc-msys) |
| Observer | `scripts/proof.py` |
| Result | **Passed** |

## Steps

1. Phase 1 — marker self-test: run each marker value the way Git runs it (shell-valued keys via `sh -c`, script-valued keys through `sh`) and assert the marker is recorded.
2. Phase 2 — positive control per program-valued key: in an isolated fixture set only that key, run the operation that reaches it WITHOUT the design flags, and assert the exact marker runs. `filter.<n>.process` has its own fixture because it masks clean, smudge and textconv. `ext::` and insteadOf use `protocol.ext.allow=always`; `core.gitProxy` uses `protocol.git.allow=always`.
3. Phase 3 — neutralisation: one repository sets every key (generic, dotted `filter.d.d`, spaced `diff.d d`, included via `include.path`/`includeIf`, remotes over local/HTTP/ssh/git, a submodule with its own filter and upload-pack), a user-level and a system-level credential helper. Each operation Peer Spec actually runs (status, for-each-ref incl. `--contains`, ls-tree, rev-parse `--verify X^{commit}`, symbolic-ref, worktree list/add, switch forms, check-ref-format, per-remote fetch) runs with the design §6 flags; assert no repository program runs, and for network operations that only the user-level/system helper or ssh marker runs.
4. Environment: allowlist plus `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat`, `LC_ALL=C`, `GIT_CONFIG_SYSTEM` pointing at a temporary system config (no `GIT_CONFIG_NOSYSTEM`, so the `--system` path is covered). `--no-optional-locks` is added only to inspection.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| Marker self-test (`sh -c`): `filter-clean` | records its marker | filter-clean | yes |
| Marker self-test (`sh -c`): `filter-smudge` | records its marker | filter-smudge | yes |
| Marker self-test (`sh -c`): `diff-textconv` | records its marker | diff-textconv | yes |
| Marker self-test (`sh -c`): `diff-command` | records its marker | diff-command | yes |
| Marker self-test (`sh -c`): `diff-external` | records its marker | diff-external | yes |
| Marker self-test (`sh -c`): `merge-driver` | records its marker | merge-driver | yes |
| Marker self-test (`sh -c`): `git-proxy` | records its marker | git-proxy | yes |
| Marker self-test (`sh -c`): `uploadpack` | records its marker | uploadpack | yes |
| Marker self-test (`sh -c`): `pager` | records its marker | pager | yes |
| Marker self-test (`sh -c`): `repo-ssh-command` | records its marker | repo-ssh-command | yes |
| Marker self-test (`sh -c`): `git-ssh` | records its marker | git-ssh | yes |
| Marker self-test (script via `sh`): `fsmonitor` | records its marker | fsmonitor | yes |
| Marker self-test (script via `sh`): `repo-askpass` | records its marker | repo-askpass | yes |
| Marker self-test (script via `sh`): `alternate-refs` | records its marker | alternate-refs | yes |
| Marker self-test (script via `sh`): `gpg-program` | records its marker | gpg-program | yes |
| Marker self-test (script via `sh`): `hook-pre-commit` | records its marker | hook-pre-commit | yes |
| Positive control: `filter.evil.clean` via `git diff` | `filter-clean` runs without the flags | exit 0; ran: filter-clean | yes |
| Positive control: `filter.evil.smudge` via worktree checkout | `filter-smudge` runs without the flags | exit 0; ran: filter-smudge | yes |
| Positive control: `filter.evil.process` via `git diff` | `filter-process` runs without the flags | exit 0; ran: filter-process | yes |
| Positive control: `diff.evil.textconv` via `git diff` | `diff-textconv` runs without the flags | exit 0; ran: diff-textconv | yes |
| Positive control: `diff.external` via `git diff` | `diff-external` runs without the flags | exit 0; ran: diff-external | yes |
| Positive control: `merge.evil.driver` via `git merge` | `merge-driver` runs without the flags | exit 0; ran: merge-driver | yes |
| Positive control: `core.fsmonitor` via `git status` | `fsmonitor` runs without the flags | exit 0; ran: fsmonitor | yes |
| Positive control: `core.hooksPath` pre-commit via `git commit` | `hook-pre-commit` runs without the flags | exit 0; ran: hook-pre-commit | yes |
| Positive control: `credential.helper` via HTTP 401 fetch | `repo-credential-helper` runs without the flags | exit 128; ran: repo-credential-helper | yes |
| Positive control: `credential.http://127.0.0.1:<port>.helper` via HTTP 401 fetch | `repo-url-credential-helper` runs without the flags | exit 128; ran: repo-url-credential-helper | yes |
| Positive control: `core.askPass` via HTTP 401 fetch | `repo-askpass` runs without the flags | timed out; ran: repo-askpass | yes |
| Positive control: `core.sshCommand` via `ssh://` fetch | `repo-ssh-command` runs without the flags | exit 128; ran: repo-ssh-command | yes |
| Positive control: `core.gitProxy` via `git://` fetch | `git-proxy` runs without the flags | exit 128; ran: git-proxy | yes |
| Positive control: `remote.local.uploadpack` via local fetch | `uploadpack` runs without the flags | exit 128; ran: uploadpack | yes |
| Positive control: `diff.<n>.command` via `git diff` | `diff-command` runs without the flags | exit 0; ran: diff-command | yes |
| Positive control: `core.pager` over a pipe | `pager` runs, else recorded not exercised | nothing (NOT EXERCISED: Git starts no pager over a pipe; Peer Spec always pipes) | yes |
| Positive control: `filter.inc.clean` via `include.path` then `git diff` | `included-filter-clean` runs without the flags | exit 0; ran: included-filter-clean | yes |
| Positive control: `gpg.program` via signed `git commit` | `gpg-program` runs without the flags | exit 0; ran: gpg-program | yes |
| Positive control: `gpg.ssh.program` via signed `git commit` | `gpg-ssh-program` runs without the flags | exit 128; ran: gpg-ssh-program | yes |
| Positive control: `ext::` remote via fetch | `ext-command` runs without the flags | exit 128; ran: ext-command | yes |
| Positive control: `url.<base>.insteadOf` rewriting to `ext::` via fetch | `ext-insteadof` runs without the flags | exit 128; ran: ext-insteadof | yes |
| Positive control: `GIT_SSH` via `ssh://` fetch | `git-ssh` runs without the flags | exit 128; ran: git-ssh | yes |
| Positive control: `core.alternateRefsCommand` via alternates | `alternate-refs` runs without the flags, else recorded not exercised | direct for-each-ref: False; fetch-from-borrower: False (NOT EXERCISED on this host/Git) | yes |
| FINDING: recursing `switch` runs the submodule's own filter | submodule `filter.sf` runs (design computes overrides from the superproject only) | sub-filter-clean, sub-filter-smudge | yes |
| Mitigation: `switch --no-recurse-submodules` + `submodule.recurse=false` | submodule filter does NOT run | nothing | yes |
| Driver-name parsing finds dotted and spaced names | `(filter, d.d)` and `(diff, d d)` among parsed names | (filter,evil), (diff,evil), (merge,evil), (filter,d.d), (diff,d d), (filter,included), (diff,included) | yes |
| `git status --porcelain=v1 -z --untracked-files=normal` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git status --porcelain=v1 -z --untracked-files=all --ignored=matching` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git for-each-ref --format=%(refname)%00%(symref) refs/heads refs/remotes` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git for-each-ref --contains HEAD --format=%(refname) refs/heads refs/remotes refs/tags` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git worktree list --porcelain -z` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git ls-tree -r -z --full-tree HEAD --` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git rev-parse --path-format=absolute --git-common-dir` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git rev-parse --verify main^{commit}` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git rev-parse --verify --quiet HEAD` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git symbolic-ref --quiet --short HEAD` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git check-ref-format refs/heads/proof/new` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git log -1 --format=%H` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git switch --no-overwrite-ignore --no-track -c proof-branch -- feature` | no repository program runs | exit 0; ran: nothing | yes |
| `git switch --no-overwrite-ignore -- main` | no repository program runs | exit 0; ran: nothing | yes |
| `git worktree add -- C:/Users/example-user/AppData/Local/Temp/p7-vo9h0u90/wt-feature feature` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git worktree remove -- C:/Users/example-user/AppData/Local/Temp/p7-vo9h0u90/wt-feature` | no repository program runs | exit 0; ran: nothing | yes |
| `git fetch local --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command, system-credential-helper | exit 0; ran: nothing | yes |
| `git fetch http --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command, system-credential-helper; fails as expected | exit 128; ran: global-credential-helper, system-credential-helper | yes |
| `git fetch ssh --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command, system-credential-helper; fails as expected | exit 128; ran: global-ssh-command | yes |
| `git fetch gp --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command, system-credential-helper; fails as expected | exit 128; ran: nothing | yes |
| `git fetch --all` (must NOT be used by T1.19) | repository `uploadpack` runs: child fetches drop `--upload-pack` | global-credential-helper, global-ssh-command, system-credential-helper, uploadpack | yes |

## Notes

- Driver neutralisation: section = first segment, driver = everything between the first and last dot. Dotted (`filter.d.d`) and spaced (`diff.d d`) names are enumerated with `git config -z --name-only --get-regexp` and reset. A driver name containing `=` CANNOT be expressed through `-c key=value` (Git splits on the first `=`); such keys are passed through `GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n`. T1.19 must use the env form, or treat an `=`-named driver as non-neutralisable (REQ-055.7).
- `credential.helper=` (empty) resets the whole accumulated helper list for a URL, including URL-scoped `credential.<url>.helper`; re-adding only user-level and system helpers afterwards is therefore sufficient. Shown by the URL-scoped positive control firing without the flags and no repository helper firing with them.
- `-c remote.<name>.uploadpack=` cannot override a repository value (Git keeps the first); `git fetch --upload-pack=git-upload-pack` does, and T1.19 passes it on every fetch. `git fetch --all` does not forward `--upload-pack` to its per-remote child fetches, so T1.19 must fetch remotes one by one; `repository.rs` currently uses `fetch --all`.
- `core.gitProxy` is multi-valued and matched in order, so a later `-c` value cannot override a repository value; `git://` is disabled with `protocol.git.allow=never` for every operation (verified: the git-proxy positive control needs `protocol.git.allow=always`).
- `ext::` remotes and `url.<base>.insteadOf` rewriting to `ext::` are reached only with `protocol.ext.allow=always`; the design's always-set `protocol.ext.allow=never` blocks both. On this Git the ext transport is also off by default.
- SUBMODULE FINDING: the design computes driver and upload-pack overrides from the SUPERPROJECT config only. A checkout that recurses into a submodule runs the submodule's own `filter.<n>` drivers, and a recursing fetch runs the submodule's `remote.<n>.uploadpack`. Mitigation proven here: pass `--no-recurse-submodules` (and `-c submodule.recurse=false -c fetch.recurseSubmodules=false`) on switch/worktree-add/fetch, which stops submodule-configured programs. T1.19 must set these; `repository.rs` does not today.
- `gpg.program`/`gpg.ssh.program` run only for signing or verifying (`commit -S`, `--show-signature`). Peer Spec runs neither: its operations are status, for-each-ref, ls-tree, rev-parse, symbolic-ref, worktree, switch, check-ref-format and fetch. The positive controls prove the keys fire for a signed commit; no Peer Spec operation reaches them. `commit.gpgSign=true` and `log.showSignature=true` are set in the hostile repo and still produce no marker under the flags because Peer Spec issues no committing or signature-printing command.
- Racily-clean status: a same-size change with mtime forced to the index time was attempted; whether it forces content hashing is timing- and filesystem-dependent. The clean/smudge drivers are proven reachable by the diff and checkout positive controls, and are neutralised in Phase 3.
- `core.alternateRefsCommand` positive control: an alternates setup did not make it fire on this host/Git (consulted only during a ref advertise the harness could not drive); NOT EXERCISED, so it is not claimed neutralised. The design's empty `core.alternateRefsCommand=` is still always set.
- `GIT_SSH`/`ssh.variant`: a user-provided `GIT_SSH` is honoured for ssh fetches; the harness does not pass `GIT_SSH` for Peer Spec operations, and `core.sshCommand=false`/the user-level value is used instead.
- `core.editor` and `remote.<name>.receivepack` are set in the hostile repository but have no positive control: no operation Peer Spec runs opens an editor (no interactive commit/rebase) or pushes, so they are NOT REACHED by any Peer Spec operation. They produce no marker under the flags because no command reaches them, not because a control proved them neutralised.
- The Git 2.36 run is still open (not installed on this host); this report is for git version 2.42.0.windows.2.
- Positive controls that did NOT fire (keys reported NOT exercised, not claimed neutralised): `core.pager`

## Decision

Passed: every program-valued key with a firing positive control ran no repository-configured program under the design §6 flags during passive inspection, mutations and user-started network operations; only user-level and system credential helpers ran for network operations. REQ-055.1 holds for this Git version, so automatic status refresh stays (REQ-055.7 not triggered). T1.19 must implement: the §6 flags; `--upload-pack=git-upload-pack` per fetch with no `fetch --all`; `protocol.git.allow=never` and `protocol.ext.allow=never`; `--no-recurse-submodules` with `submodule.recurse=false`/`fetch.recurseSubmodules=false`; and `GIT_CONFIG_KEY_n` for any `=`-named driver. The Git 2.36 run stays open.
