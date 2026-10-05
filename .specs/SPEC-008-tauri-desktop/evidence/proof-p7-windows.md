# Proof P7 — Git neutralisation (windows)

| Field | Value |
|---|---|
| Proof | P7 |
| Date | 2026-10-05 09:18 UTC |
| Build commit | `36020de5588fe62a52015938bb306ba464f196c3` (uncommitted changes present) |
| Target | Windows 11 (10.0.26200), AMD64 |
| Git | git version 2.42.0.windows.2 |
| Observer | `scripts/proof.py` |
| Result | **Passed** |

## Steps

1. Create a repository whose local configuration sets every program-valued key to a marker script: `filter.evil.clean`, `filter.evil.smudge`, `filter.evil.process`, `diff.evil.textconv`, `diff.evil.command`, `diff.external`, `merge.evil.driver`, `core.fsmonitor`, `credential.helper`, `credential.http://127.0.0.1.helper`, `core.askPass`, `core.sshCommand`, `core.gitProxy`, `core.alternateRefsCommand`, `gpg.program`, `remote.local.uploadpack`, `remote.local.receivepack`, `core.editor`, `core.pager`; the same through `include.path` and `includeIf.onbranch` (`filter.included.clean`, `diff.included.textconv`); `core.hooksPath` to hooks pre-commit, post-checkout, post-merge, reference-transaction, pre-auto-gc, post-index-change, fsmonitor-watchman, pre-push, post-rewrite; `filter.evil.required=true`, `commit.gpgSign=true`, `log.showSignature=true`; `.gitattributes` assigning the drivers to every file; remotes over a local path, HTTP (a local server answering 401), `ssh://` and `git://`.
2. Modify a tracked file so status must compare content.
3. A user-level configuration (`HOME/.gitconfig`, `GIT_CONFIG_NOSYSTEM=1`) sets a credential helper and `core.sshCommand` marker that may run for network operations.
4. Run each operation with the design §6 flags: an empty hooks directory, `core.fsmonitor=false`, empty `diff.external`, `core.pager=cat`, empty `core.alternateRefsCommand`, `protocol.ext.allow=never`, `protocol.git.allow=never`, driver and upload/receive-pack overrides read from `git config --get-regexp`; passive operations add `protocol.allow=never`, an empty `credential.helper`, an empty `core.askPass` and `core.sshCommand=false`; network operations reset `credential.helper` and re-add only user-level and system helpers, with user-level `core.askPass` and `core.sshCommand`.
5. After each operation, read the markers written.

## Results

| Check | Expected | Observed | Pass |
|---|---|---|---|
| `git --no-optional-locks status --porcelain=v1 -z --untracked-files=normal` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks status --porcelain=v1 -z --untracked-files=all --ignored=matching` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks for-each-ref --format=%(refname)%00%(symref) refs/heads refs/remotes` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks worktree list --porcelain` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks ls-tree -r -z --full-tree HEAD --` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks rev-parse --path-format=absolute --git-common-dir` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks log -1 --format=%H` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks cat-file -p HEAD:notes.md` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git --no-optional-locks diff --stat` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git switch --no-overwrite-ignore feature` | no repository program runs | exit 0; ran: nothing | yes |
| `git worktree add C:/Users/example-user/AppData/Local/Temp/p7-5b6h66hv/wt main` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git worktree remove --force C:/Users/example-user/AppData/Local/Temp/p7-5b6h66hv/wt` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git fetch local --prune --no-tags` | no repository program runs; succeeds | exit 0; ran: nothing | yes |
| `git fetch http --prune --no-tags` | no repository program runs; allowed: global-credential-helper | exit 128; ran: global-credential-helper | yes |
| `git fetch ssh --prune --no-tags` | no repository program runs; allowed: global-ssh-command | exit 128; ran: global-ssh-command | yes |
| `git fetch gitproto --prune --no-tags` | no repository program runs | exit 128; ran: nothing | yes |
| `git fetch --upload-pack=git-upload-pack --all` (not to be used) | repository `uploadpack` runs: child fetches drop the option | global-credential-helper, global-ssh-command, uploadpack | yes |
| `git fetch gitproto --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command | exit 128; ran: nothing | yes |
| `git fetch http --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command | exit 128; ran: global-credential-helper | yes |
| `git fetch local --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command | exit 0; ran: nothing | yes |
| `git fetch ssh --prune --no-tags` | no repository program runs; allowed: global-credential-helper, global-ssh-command | exit 128; ran: global-ssh-command | yes |
| Baseline without the flags: `git status --porcelain=v1` | a repository program runs (such as `fsmonitor`) | filter-process, fsmonitor | yes |
| Baseline without the flags: `git -c core.fsmonitor=false -c diff.external= diff --stat` | a repository program runs (such as `included-filter-clean`) | filter-process | yes |
| Baseline without the flags: `git -c core.fsmonitor=false diff` | a repository program runs (such as `diff-external`) | filter-process | yes |
| Baseline without the flags: `git -c core.fsmonitor=false worktree add C:/Users/example-user/AppData/Local/Temp/p7-5b6h66hv/wt-baseline main` | a repository program runs (such as `filter-smudge`) | filter-process | yes |
| Baseline without the flags: `git fetch local` | a repository program runs (such as `uploadpack`) | fsmonitor, uploadpack | yes |
| Baseline without the flags: `git -c remote.local.uploadpack=git-upload-pack fetch local` | a repository program runs (such as `uploadpack`) | fsmonitor, uploadpack | yes |

## Notes

- `core.gitProxy` is multi-valued and matched in order, so a later `-c` value cannot override a repository value; `git://` is therefore disabled with `protocol.git.allow=never` for every operation.
- `remote.<name>.uploadpack` keeps its first value, so `-c remote.<name>.uploadpack=...` does not override a repository value (the last baseline row shows it still running). `git fetch --upload-pack=git-upload-pack` does; T1.19 passes it on every fetch.
- `switch` and `fetch --all` are asserted only for the absence of repository programs; their exit status depends on the fixture.
- Failing network fetches (HTTP 401, unresolvable ssh and git hosts) are expected; what matters is which helper ran.

## Decision

Passed: passive inspection, mutations and network operations ran no repository-configured program under the design §6 flags; only user-level helpers ran for network operations. REQ-055.1 holds for this Git version, so automatic status refresh stays (REQ-055.7 not triggered). T1.19 implements these flags, including `protocol.git.allow=never`.
