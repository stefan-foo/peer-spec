# ADR-001: Run the repository's hooks for Commit and Push

Status: Proposed (2026-10-24), recorded with the user's decision D2. Needs explicit approval before T2.

## Context

Every Git invocation today sets `core.hooksPath` to an empty app-owned folder (SPEC-008 D32/D33), so no repository hook
ever runs. Comparable tools run a repository's commit hooks and offer a way to skip them: Git's own `--no-verify`,
GitHub Desktop's per-commit **Bypass Commit Hooks**, JetBrains' **Run Git hooks** checkbox. A team repository's
commit-message or pre-push check is part of how the team works, and a commit made without it can be rejected later.

## Decision

For Commit and Push only, the invocation omits the `core.hooksPath` override so Git uses the repository's own setting.
**Bypass hooks** keeps the override, which is today's behaviour, and appears only after a hook fails. The project must
be trusted. Every other command keeps the empty hooks folder.

## Consequences

- Hooks are repository code running with the person's rights. The existing trusted-project gate applies and untrusted
  projects cannot commit.
- Hooks see only the environment Peer Spec passes to Git (path, home and profile folders, proxies, SSH agent, Git
  Credential Manager settings). A hook needing another variable fails here and works in a terminal (Q1); the hook's
  output is shown so the cause is visible.
- A hook may change files, including outside the specification folder; the core re-reads status after the commit and
  the popover lists the new changes. Terminal prompts stay off, so a hook waiting for input waits until Cancel.
- All hooks of the repository run for the two commands, `post-commit` included; there is no partial set.
- The override reset of repository-local filter drivers stays.

## Rejected

Hooks always off (the commit can fail a team check later), hooks always on with no bypass (a broken hook would trap
the person), a standing "Bypass hooks" checkbox (clutter for a rare need), `--no-verify` for the bypass (it would not
skip every hook; keeping today's override is exact and already proven).
