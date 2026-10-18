# Prompt: implement SPEC-021 provider settings

Paste the text below into a new Claude Code session opened in the repository root (`peer-spec`).

---

Implement **SPEC-021 — Provider settings** in the Peer Spec repository, all tasks T1–T10, and finish with everything
merged to `main` and pushed. I authorize the whole specification, including the contract changes it names (provider
status shape, settings file sections, host commands and bindings) and the deliberate real-provider probe in T5.

**Read first, in this order:** `AGENTS.md`; `.specs/README.md`; `.specs/SPEC-021-provider-settings/requirements.md`
(decisions D1–D10 are settled; this file wins over everything else in the folder), `design.md`, `tasks.md`,
`design/proposal.html` (open it in the browser pane; it is the reference for structure and density) and
`evidence/research.md` §1 (where today's code lives). Then `docs/features/settings-and-storage.md` and
`docs/features/agent-and-proposals.md`.

**Branch and worktrees.** Work on `feature/SPEC-021-provider-settings`, cut from an up-to-date `main`, in its own
worktree. Do not touch other people's uncommitted work or `git stash` entries in the main checkout (`stash@{0}` holds
someone's work from 2026-10-16). Frozen and implemented specifications are read-only; record anything that overrides
them in SPEC-021.

**Use subagents whenever a piece of work can be handed off**, and keep your own context for coordination, design
judgement and review:
- Haiku: lookups, reading files to answer a narrow question, simple research, mechanical edits (renames, moving rows
  between components, doc touch-ups, test fixture updates).
- Sonnet (high effort for UI): well-specified UI slices (Providers page, Models grouping, the model menu frame),
  host commands and bindings, e2e scenarios, docs.
- Opus at medium effort: core contracts and anything security- or platform-sensitive (`SignInState`, Codex sign-in
  over app-server, the settings file move, Claude Code discovery and cache, protection reporting).
- Run independent tasks in parallel in **separate worktrees**, one writer per set of files. Natural parallel lanes:
  T1 (model menu, desktop only) | T2 + T3 (core status and settings file) | T5 (probe, read-only). T4 after T2; T6
  after T5; T7 after T2/T3 (T4 for the Codex buttons); T8 after T7; T9 and T10 last.
- Share the cargo target directory between worktrees to save disk, but clean the workspace members before each run so
  worktrees never test each other's code.

**Rules that matter here.**
- Never read, store or pass provider credentials; never pass `--bare`; Codex sign-in only through app-server methods
  where Codex owns the browser flow (never `chatgptAuthTokens`); Claude Code sign-in is a copyable `claude auth login`
  only (REQ-135).
- Protection (REQ-142): on macOS Claude Code command turns keep requiring Claude Code's sandbox; Settings shows each
  provider's real protection; nothing claims protection the core did not establish. macOS is best-effort and
  unvalidated on this Windows machine: say so, do not stub platform code.
- No interface code may assume exactly two providers (REQ-143).
- The model menu must not change size between models and must not use a fixed pixel width (REQ-137). Note: CSS
  `repeat(auto-fit, minmax(max-content, 1fr))` is invalid; use the wrapping flex row plus an invisible sizer as
  `design.md` describes.
- Match the current app's density exactly: extra padding versus today's Settings is a regression. Sentence case,
  arrow cursor on buttons, disabled control plus tooltip instead of hint text, optional explanations behind an info
  popover, layouts fluid from 900 px main window and 420 px discussion window.
- The app has no users: no compatibility code for old settings files; invalid values are typed errors.
- T5 is a deliberate real call to the installed `claude`: record the transcript in `evidence/`. If `initialize`
  triggers a model call or cost, keep the curated list and record why (Q3 → D7 not adopted).

**Validation (Windows).** Core: `pwsh scripts/test-core.ps1 -p peer-spec-core <filter>` (focused filters only; never
the full suite while other builds run). Desktop from `desktop/`: `npm run typecheck`, `npx vitest run <paths>`. E2e:
`pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs <scenario>`; run the e2e scenarios
yourself before any UI merge (write logs to a file, use the fake providers), add the scenarios `tasks.md` names
(`model-menu-frame`, `providers-page`, `models-page`) and keep the existing ones passing. Build as few times as
possible: finish a coherent set of edits, then build once.

**Before each merge to `main`** (merge lanes as they finish, two or three at a time): run `/simplify` and then
`/code-review --fix` over the combined diff of the branches being merged, fix what they find, re-run the focused
checks that the fixes touch, then merge.

**Definition of done.**
- All tasks T1–T10 done or explicitly reported as not done with the reason; `tasks.md` updated with what was and was
  not validated (and on which OS); `evidence/` holds the T5 probe and T10 policy re-check.
- `docs/features/settings-and-storage.md` and `agent-and-proposals.md` updated with each change and its focused
  validation command; settings search finds every moved control.
- `.specs/README.md` updated: SPEC-021 moved to Implemented (or In progress with what is left).
- Everything merged to `main` and **pushed to `origin`**. Report: summary, changed areas, validation run and not run
  (with the exact commands still needed, e.g. macOS), and remaining risks.
