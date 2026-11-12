---
name: implement
description: Implement an explicitly requested Peer Spec change, validate it, commit with the local Git identity, merge to main, push and remove the task-owned implementation worktree. Run only when the user explicitly invokes implement; larger changes also run the project csimplify and code-review -fix workflows.
disable-model-invocation: true
---

# Implement

Complete the authorized implementation and publish it to `main`. Explicit invocation authorizes
commits, merging to `main` and pushing that branch for the requested scope. A plan or an ordinary
implementation request does not invoke this workflow. Follow any narrower instructions in the
current request. Requests to explain, review or edit this skill do not invoke its implementation
or publication workflow. Dependency additions and unresolved domain decisions still require their
usual authorization.

## Establish the increment

- Read applicable `AGENTS.md`, relevant source, callers, tests and feature documentation. If the
  user names a specification, read its active requirements, design and tasks; keep implemented
  specifications frozen. Routine fixes and small features need no new specification.
- Inspect the current branch, worktrees, status, staged and unstaged changes, untracked files and
  configured remotes. Identify the task's existing changes and preserve unrelated work.
- Fetch the remote that tracks `main`; use repository evidence to choose it rather than assuming
  a remote name. Work on a `feature/` branch unless the user specifies another name. Bring remote
  changes into the task without resetting, stashing or overwriting someone else's work.
- Briefly identify the authorized scope, validation and useful independent responsibilities.
- Choose isolation proportional to the work, following `AGENTS.md`: prefer a task-owned
  implementation worktree for substantial features; small isolated edits may use the primary
  worktree. Reuse a suitable task-owned worktree when available. Record the starting base,
  branches, worktree paths and task-owned output paths for integration, review and safe cleanup.
  For multiple workers, designate one task branch/worktree as the integration checkout.

## Keep a durable task record

For substantial work, maintain a concise task Markdown file in the retained checkout, for example
`.local/tasks/<task>.md`. Create it during setup and include the authorized scope, stable task IDs,
user decisions, owners, dependencies, base/branches/worktrees, completed and remaining work,
validation commands and results, blockers, and the next concrete action. Keep implementation
progress separate from approval: a proposed task is not authorization to perform it.

Update the record after meaningful decisions, completed slices, review findings, validation runs
and integrations, and before a handoff or context reset. Read it when resuming and verify it against
Git and current files. Do not rely on chat memory or a stale checkbox; mark work complete only with
evidence. Keep the final record accessible after task-worktree cleanup and link it in the report.
Do not include credentials, private provider output or unrelated user data.

## Delegate when useful

The agent is free to spawn subagents, especially when the task has multiple responsibilities
that can proceed in parallel. Delegation is a choice, not a quota.

- Assign each worker a bounded responsibility and owned files. Give it the relevant decisions,
  interfaces, validation and dependencies. Tell it that others may be working in the repository:
  preserve their edits and adapt to them. Keep dependent tasks ordered.
- Prefer a separate branch and worktree for each worker implementing an independent feature or
  coherent slice, based on the agreed task base. Agree on interfaces before dispatch; coordinate
  shared files through one owner and sequence dependent work. Read-only reviewers need no extra
  worktree. Workers return their commits, changed scope, validation and unresolved concerns;
  they do not merge to `main` or push independently.
- Give every worker the repository's machine-wide build/E2E limits and identify the coordinator
  that grants execution slots. Normally defer builds and E2E until integration; workers may run
  lightweight focused checks within the shared resource budget. Preserve shared caches and do
  not create redundant builds just because another worktree exists.
- Choose available models and reasoning levels for the actual task. Use inexpensive models or
  lower reasoning for bounded lookups, mechanical edits and straightforward checks; use more
  capable models or deeper reasoning for uncertain design, security, persistence, concurrency
  and difficult debugging. Do not duplicate investigations or keep idle agents running.
- Keep simple work in the parent when delegation would cost more than it saves. If model or
  worktree selection is unavailable, use the available tools without claiming otherwise.
- Review the workers' results and integrate them; the coordinating agent owns the final outcome.

## Implement and integrate

Complete one reviewable vertical increment. Preserve behavior outside the task, put rules in
their owning layer and regenerate affected outputs through the repository workflow. Update
focused behavioral tests and matching feature documentation; update tasks and evidence only
when the work belongs to an active specification.

Integrate completed worker branches into the task integration branch in dependency order. Resolve
routine conflicts without discarding either side and inspect the combined behavior, including
shared files and generated outputs. Keep unfinished work off `main`. For a single worker, its
task branch can serve as the integration branch without another worktree.

Run the following review passes over the combined task diff, including committed worker changes
and uncommitted integration edits. Supply the recorded base and intended scope explicitly so a
clean working tree does not hide already committed work from review. Schedule required checks
through the coordinator; defer the final expensive validation until review fixes are integrated.

## Choose the review depth

Use judgment based on risk and independent responsibilities, rather than a line-count threshold.
Larger changes include work across core/host/interface boundaries, public or serialized
contracts, source safety, persistence, security, concurrency, provider lifecycle, or substantial
UI state and interactions. Small changes include isolated wording or documentation edits and
straightforward local fixes whose correctness is easy to establish. Briefly state the choice.

For larger changes, before merging and pushing:

1. Explicitly run [csimplify](../csimplify/SKILL.md) over the complete task diff, including new
   files and integrated worker changes. Apply only justified improvements.
2. Explicitly run [code-review](../code-review/SKILL.md) with `-fix` over that same scope. `--fix`
   is an equivalent spelling. Resolve confirmed actionable findings and recheck affected behavior.
3. Review the final combined diff. If later edits materially change the reviewed implementation,
   review those edits before publishing. Do not repeat full passes over unchanged work.

These two passes are optional for small changes. Explain a skip briefly; focused verification
and a final diff review still apply. Neither review requires a token change when the code is
already clear and correct.

## Validate the integrated result

- The coordinator runs or assigns one validation owner for the combined revision. Follow the
  machine-wide build and E2E limits in `AGENTS.md`; worker count is not test capacity. Normally
  finish implementation, integration and review fixes, then build once and run the narrowest
  meaningful checks plus required project checks from the integration checkout.
- Use the existing E2E runner's serial default or `--jobs 2` when appropriate; preserve its
  exclusive-scenario scheduling. Select the executable built from the integrated revision with
  `PEER_SPEC_E2E_APP` when needed. Do not rebuild or replace that executable during E2E runs.
- Investigate failures before changing code. Fix them in the integration checkout or delegate a
  bounded correction from the current integrated revision. Merge the correction back, review
  the affected diff, and rebuild or rerun only checks invalidated by the fix or failure. Keep
  initial failures and rerun results in the validation report.
- For UI changes, inspect the rebuilt real window with its production toolbar configuration.
  Report unverified platforms and states, with the commands still needed where a command exists.

## Commit, merge and push

Every commit this workflow creates, including worker and merge commits, uses the Git identity
configured locally for the repository (`user.name` and `user.email` from the repository, then
global, Git configuration). Do not set `GIT_AUTHOR_*` or `GIT_COMMITTER_*`, do not change Git
configuration, and do not add agent, assistant, co-author or sign-off attribution. Check
`git config user.name` and `git config user.email` before the first commit and stop if either is
empty.

```sh
git commit -m 'Describe the resulting behavior'
```

Inspect each new commit's author and committer fields to confirm they match the configured
identity.
Do not rewrite pre-existing history or other people's commits to change their identity.

- Stage only authorized changes, including the requested project skills. When an authorized
  file also contains unrelated edits, stage only the authorized hunks with patch staging or an
  equivalent selective method. Verify the staged diff before committing; preserve unrelated
  hunks, untracked files and existing worktrees. Create reviewable commits.
- Fetch again before merging to `main`. Bring any new remote `main` changes into the task
  integration branch first, resolve routine conflicts without discarding either side, and review
  and validate affected behavior. Then merge the reviewed, validated task into `main`, using
  the same configured Git identity for a merge commit. If this merge introduces further changes,
  review and check their affected behavior before pushing.
- Push only `main` to its configured remote, with a normal fast-forward push. Never force-push,
  bypass protections or publish unrelated branches. On a concurrent remote update, fetch,
  integrate and verify the changed scope; stop if access or unresolved decisions block progress.
- Verify that remote `main` names the intended commit before removing any task worktree.
- Remove the task-owned implementation worktree and any task-owned temporary worker worktrees
  after successful publication. Run cleanup from a retained checkout, using `git worktree remove`
  without force. Verify that each worktree has no uncommitted or untracked work before removal.
  Never remove the primary checkout or unrelated worktrees. If safe removal is blocked, retain
  the worktree and report its path and the blocker.
- Also delete the build output those worktrees leave behind that the next build recreates
  anyway: their private Cargo target directories (`PEER_SPEC_TARGET_DIR`), temporary validation
  checkouts, e2e run data and stray build logs. Keep download caches (Cargo registry, npm cache,
  the prepared CEF and SQLite) and shared or other sessions' caches.
- Confirm the removed worktrees are absent from `git worktree list`. Report the commit IDs,
  validation, worktree and cache cleanup outcome and the space freed.
