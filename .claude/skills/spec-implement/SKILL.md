---
name: spec-implement
description: Implement one named Peer Spec specification (.specs/SPEC-NNN-*) end to end with subagents in separate worktrees, /simplify and /code-review --fix before each merge, docs and evidence updated, merged to main and pushed. Use only when the user runs /spec-implement with an explicit specification.
argument-hint: SPEC-NNN [tasks, e.g. T1-T4] [extra authorization notes]
disable-model-invocation: true
---

# /spec-implement

Implement one specification of this repository from its settled decisions to `main`, pushed.

## 0. Require a clear target (stop otherwise)

The arguments must name exactly one specification by ID (`SPEC-026` or the folder name). Resolve it to one folder
under `.specs/`.

- **No ID, more than one, or an ID that matches no folder:** do not guess (not from recency, not from the board).
  Ask with `AskUserQuestion`, offering the specifications listed under "Ready or drafted" in `.specs/README.md`, and
  wait.
- **Not ready:** if its `requirements.md` still has open questions that affect the work, or it has no `tasks.md`,
  stop and list what is missing (offer to write design and tasks first). Implemented or frozen specifications are
  read-only: refuse and say so.
- **Scope:** the authorized scope is the tasks named in the arguments, or all tasks in `tasks.md` when none are named.
  Invoking this skill with a specification authorizes those tasks and the contract changes the specification itself
  names (schemas, wire shapes, settings files, host commands, bindings) and the real-provider calls it lists as
  deliberate. Nothing beyond that: a new dependency, a contract change the specification does not name, or ambiguity
  about contracts, persistence, security or provider behaviour → stop and ask.
- Before starting, state in two or three lines: the specification, the tasks in scope, the lanes you plan (section
  3), and anything you will not do. Then proceed without waiting unless something above required a question.

## 1. Read first, in this order

1. `AGENTS.md` (repository rules win over this skill where they conflict).
2. `.specs/README.md` (status, next free IDs).
3. The specification: `requirements.md` (settled decisions win over everything else in the folder), `design.md`,
   `tasks.md`, `design/*.html` (open in the browser pane; it is the reference for structure and density),
   `evidence/` (where today's code lives, probes, research).
4. The `docs/features/<area>.md` pages the tasks touch.
5. Specifications it builds on, as background only.

## 2. Branch, worktrees, other people's work

- Work on `feature/<spec folder name>`, cut from an up-to-date `main` (`git fetch`, fast-forward), in its own worktree.
- Never touch other people's uncommitted work or `git stash` entries in the main checkout; if `main` has local changes,
  leave them alone.
- Implemented and frozen specifications are read-only: record anything that overrides them in the current
  specification.
- The Tauri app is the only app; macOS-specific core and host wiring is best-effort and reported as unvalidated.

## 3. Delegate: subagents whenever work can be handed off

Keep your own context for coordination, design judgement and review. Brief every subagent with: owned files, settled
behaviour (quote the decision IDs), contracts to preserve, the project organisation rules, and the exact validation to
run.

| Model | Use for |
|---|---|
| Haiku | Lookups, reading files to answer a narrow question, simple research, mechanical edits (renames, moving rows between components, doc touch-ups, fixture updates). |
| Sonnet (high effort for UI) | Well-specified slices: UI screens following the design reference, host commands and bindings, e2e scenarios, scripts, docs. |
| Opus, medium effort | Core contracts and anything security-, persistence-, concurrency- or platform-sensitive. |

- New implementation work goes to Claude subagents (worker, worker-sonnet-high, worker-opus-medium, worker-light), not
  Codex.
- Derive **parallel lanes** from the dependencies in `tasks.md`: independent tasks run at the same time in **separate
  worktrees**, one writer per set of files; dependent tasks wait for their prerequisite to merge. Write the lane plan
  down before starting.
- Share the cargo target directory between worktrees to save disk, but clean the workspace members before each run so
  worktrees never test each other's code.
- Real provider calls (Codex, Claude Code) only where the specification lists them as deliberate; record transcripts
  and results in its `evidence/`.

## 4. Rules that apply to every task

- Follow the specification's decisions exactly; do not redesign. If the code contradicts a decision, stop and ask.
- Never read, store or pass provider credentials; never pass `--bare` to Claude Code.
- Protection and sandbox claims come only from what the core established; never claim a UI, security or recovery
  property from a mockup, schema field or lint result.
- The app has no users: no compatibility code for old builds, settings or data; delete replaced code; invalid or
  missing values are typed errors, never defaults.
- UI: match the current app's density exactly (extra padding is a regression); sentence case; arrow cursor on
  buttons; disabled control plus tooltip instead of hint text; optional explanations behind an info popover; layouts
  fluid from the 900 px main window and the 420 px discussion window; no fixed pixel widths where the specification
  asks for fluid layout.
- Rust owns domain rules, persistence and provider behaviour; views and host bridge code do not.
- Documentation: rustdoc / TSDoc on new production types; no narrating comments.

## 5. Validation (build as few times as possible)

Finish a coherent set of edits, then build and check once; repeat only after a failure or a relevant change.

- Core (Windows): `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>`; focused filters only, never the full suite
  while other builds run. macOS: `./scripts/test-core.sh -p peer-spec-core <filter>` (cannot run here: report it as
  not run with the exact command).
- Desktop, from `desktop/`: `npm run typecheck`, `npx vitest run <paths>`.
- E2e: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>`. Run the scenarios yourself
  before any UI merge (logs to a file, fake providers), add the scenarios `tasks.md` names, keep existing ones passing.
  Small independent scenarios; triage harness versus product; timebox flaky checks.
- Renderer protocol changes: regenerate with `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` as `AGENTS.md` describes.

## 6. Before each merge to main

Merge lanes as they finish, two or three branches at a time:

1. Run `/csimplify` over the combined diff of the branches being merged; apply what it finds.
2. Run `/code-review --fix` over the same combined diff; fix what it confirms.
3. Re-run the focused checks the fixes touched (and the e2e scenarios for UI changes).
4. Merge into `main` with a merge commit, then continue the remaining lanes from the new `main`.

## 7. Definition of done

- Every task in scope done, or reported as not done with the reason; `tasks.md` updated with what was and was not
  validated, and on which OS; `evidence/` holds the probes and real-call results.
- Each changed behaviour documented in its `docs/features/<area>.md` entry with its focused validation command.
- `.specs/README.md` updated: the specification moved to Implemented, or In progress with what is left; next free IDs
  kept correct.
- Everything merged to `main` and **pushed to `origin`** (this skill is the user's explicit request to push).
- Cleaned up once remote `main` names the merged commit (section 8).
- Final report: summary; changed areas; validation run and not run (with the exact commands still needed, e.g.
  macOS); assumptions and remaining risks; what was cleaned up and the space freed.

## 8. Clean up after the push

Drive C: is small and every worktree build leaves 15-20 GB behind, so remove everything this implementation created
once its work is on remote `main`:

- **Worktrees:** every worktree created for the implementation and its lanes. Check each has no uncommitted or
  untracked work and that its branch is merged, remove a `desktop/node_modules` junction first (`cmd /c rmdir`;
  `git worktree remove` follows junctions and would empty the main checkout's), then `git worktree remove` without
  force and confirm it is gone from `git worktree list`. Keep the branches.
- **Build output that the next build recreates anyway:** the private Cargo target directories made for these
  worktrees (`PEER_SPEC_TARGET_DIR`, e.g. `%LOCALAPPDATA%\pst-*`), temporary validation checkouts and their targets,
  e2e run data directories, and build logs written outside `.build/`.
- **Keep download caches and shared state:** the Cargo registry and git caches, the npm cache, the prepared CEF and
  reviewed SQLite under `%LOCALAPPDATA%`, the main checkout's shared `peerspec-target` and `.build/`, fake or real
  provider installs used by tests (e.g. `pst-opencode2`), and anything owned by another session or worktree.
- If a removal is blocked (a file still held, unmerged or uncommitted work), keep it and report its path and the blocker.
