# SPEC-016 — Agent workspace

Status: **Implemented on 2026-10-14 (T1–T15) with the user's amendments recorded under "Scope trim" in [tasks.md](tasks.md); evidence in [evidence/README.md](evidence/README.md).** Original status: **Approved by the user on 2026-10-12 (fifth draft). Amended by the user on 2026-10-13: D20 and REQ-110 are
simplified to one kind of queued message and the existing "Steer now" action working for every provider (the "this
turn" / "after this turn" row kinds, their keys and menu are removed). Implementation not yet authorized; each task
needs its own authorization.** Q2–Q4 take their proposed defaults unless the user says otherwise. Four
adversarial reviews against the code were made the same day; this draft resolves their findings and the user's
answers (D11–D22). The mid-turn message behaviour (REQ-110) was verified on the installed Claude Code 2.1.293 and
its documentation (see [analysis.md](analysis.md) §7). Design and tasks are drafts beside this file; implementation starts only
after the user approves the requirements and authorizes a task. Background: [analysis.md](analysis.md).

## Outcome and scope

An agent turn that may change a specification no longer describes its edits in a structured result. It edits a
**workspace**: a private, core-owned copy of the specification that the agent's own tools (and, where the provider's
sandbox confines them, its commands and scripts) write to directly. When the turn ends, the core derives the proposal
by comparing the workspace with the base it was copied from: modified, added, deleted and renamed files. Review,
acceptance, block acceptance, auto-accept, conflict detection, journalled installation and recovery stay as they are,
extended to added and deleted files, and every applied change gains a **Revert**.

In scope: the core (`crates/peer-spec-core`: agent capture, continuity and prompts, the Codex and Claude Code
policies and probes, proposal derivation and persistence, preview and installation, recovery, LAN edit publication,
storage maintenance), the Tauri interface (`desktop/`: review of added, deleted and renamed files, Revert, the storage
category), the generated desktop bindings, the FFI types the Swift app needs, and the feature documentation.

macOS is not ignored: the core's macOS paths (atomic exchange, Seatbelt, Claude Code's Bash sandbox) and the FFI
types the Swift app needs are written alongside the Windows work, best-effort, so that running Peer Spec on macOS
afterwards needs small fixes rather than new design (REQ-109). Their validation waits for an Apple Silicon host; the
Swift app's new review screens are a later increment.

Out of scope: three-way merge; handing a specification to an implementation agent in a repository worktree (a later
specification; D9 keeps the door open); changes to creation proposals (SPEC-014) beyond what D10 states; binary or
image files written by the agent (Q2); new providers; keeping pre-upgrade agent sessions usable (D14).

## Relationship to existing specifications

| Document | Relationship |
|---|---|
| [SPEC-001](../SPEC-001-local-macos-workbench/requirements.md) ADR-003 | Its rejection stands: Peer Spec never replaces the agent's own tools with app-owned file tools, and shell and scripts stay available where a sandbox confines them. This specification widens where those tools may write, from a scratch folder to the workspace. |
| [SPEC-002](../SPEC-002-agent-editing-coordination/requirements.md) | Background. Editing modes, queues, the Single worker, conflict policies and reconciliation turns keep their meaning. "Captured source" becomes the workspace base (REQ-100). The implicit rejection of outstanding proposals when a person posts (`docs/features/agent-and-proposals.md`, "Posting another message rejects outstanding suggestions") is replaced by REQ-102.3 (D11). |
| [SPEC-007](../SPEC-007-core-foundations/requirements.md) | Background. The object store, journalled source operations (REQ-049, including 049.7 intent rows) and the no-writer-while-walking rule (REQ-050.1) bind every file step here (REQ-104, REQ-100.7). |
| [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) | Background. The containment policy (D5, ADR-004) gains the workspace as its one non-temporary writable grant and a new policy version (REQ-105). The portable source application (ADR-003, design §4.5) is extended to added and deleted files (REQ-104). The platform boundary (ADR-006) is kept (REQ-109.2). |
| [SPEC-009](../SPEC-009-lan-collaboration/requirements.md) | A guest's agent proposes through the same derived proposal; the wire edit gains added and deleted files behind an optional capability (REQ-106). Host-only acceptance (REQ-019.2) and the host's undo of a guest's applied edit (D12, revision 2026-10-10) are fulfilled by REQ-103. |
| [SPEC-010](../SPEC-010-claude-code-provider/requirements.md) | REQ-066.1 ("writes only to the run's scratch"), REQ-066.2's enforcement matrix and REQ-067.1 ("edit permission only inside scratch", "collected from scratch through the same checked proposal path") are superseded by REQ-105; "Claude Code SHALL not write canonical specification files" stands. REQ-066.3 (`--restricted`) stays the default and may be relaxed only by the user's setting of REQ-105.4 (D13). The structured output keeps the answer and the reconciliation decision and loses the edit list (REQ-101.6). E13's "no write tool" is superseded. E7 / REQ-067.3 and REQ-067.11 (steering as interrupt-then-queue) are retired by REQ-110: "Steer now" delivers a queued message into the running turn for every provider, Claude Code included, and never interrupts it. |
| [SPEC-008](../SPEC-008-tauri-desktop/requirements.md) D42 and `docs/features/agent-and-proposals.md` "Follow-ups" | The follow-up list, its merge rules, its keys and its Held rules stay unchanged. Only "Steer now" changes: it works for every provider and posts the message when delivery is evidenced (D20, REQ-110). |
| [SPEC-014](../SPEC-014-chat-first-discussions/requirements.md) | Background. Creation proposals keep their own table, staged-file reading and journal (D10). DD-06's "edit proposals keep their digest encoding and every reader" is changed by REQ-108.1 (a new digest domain for entry evidence; old rows unchanged). Its out-of-scope line on renames and deletions is superseded by REQ-101. |
| [SPEC-015](../SPEC-015-desktop-app-redesign/requirements.md) | Background. Inline review (REQ-092), auto-accept wording (D10), agent modes (D2, D16) and the guest proposal flow (REQ-093.5, "with provenance and revert" → REQ-103) apply to derived proposals; Revert joins the review controls (REQ-107). |

## Decisions

### Recorded with the user — 2026-10-12

| ID | Decision |
|---|---|
| D1 | **The agent never touches canonical state.** It works in a workspace the core owns; the core derives the change from bytes, never from the agent's description of it; a change reaches the specification only through a decision: a person's Accept, or auto-accept with Revert. |
| D2 | **Copy, not live tree.** The workspace is a private copy of the specification, not the specification folder with a snapshot. Reasons: a guest's agent (SPEC-009) cannot write the host's folder; inline review (SPEC-015 REQ-092) needs the canonical text plus changes against it; and the user and the agent never edit the same file at the same time. |
| D3 | **The turn is the review unit.** No per-edit approval prompts from either provider are used; the workspace boundary replaces them. |
| D4 | **One workspace per agent context**: a discussion's context in the separate-session modes, the specification's worker context in One session mode (`EditingMode::SingleWorker`; "One session" and "Single worker" are the same thing). Successive turns build on the same workspace. |
| D5 | **Commands and scripts may edit the workspace wherever the provider's OS sandbox confines their writes to it.** Codex: on every platform, its sandbox is required already. Claude Code: edit tools only by default; Bash is a user setting (D13). The agent is told which it has. |
| D6 | **Revert is an inverse proposal built from what was actually written** (the applied operations' evidence, not the proposal's base), published and applied through the same journalled path, so evidence stays append-only and recovery rules apply unchanged. |
| D7 | **Auto-accept keeps today's meaning**: after the turn the derived proposal is applied under the specification's conflict policy (unchanged targets; or a clean merge or reconciliation where the policy allows), otherwise it waits for review. The wording stays "auto-accept" (SPEC-015 D10). |
| D8 | **Added and modified files are text** (Markdown and configuration text kinds, as today). A workspace file of another kind is reported to the user and the agent and left out of the proposal (Q2 may widen this). |
| D9 | **The workspace is an abstraction with one kind for now**, a specification copy. A later specification adds a repository worktree kind for "Implement this specification"; nothing here may assume the workspace is always a copy. |
| D10 | **Creation proposals are unchanged.** A new specification still arrives through SPEC-014's creation proposal, staged files and journal. Unifying it with the workspace is a later change. |
| D11 | **Posting a follow-up keeps the pending proposal, in every mode.** A person's message no longer rejects outstanding proposals; the next turn in that context continues on its workspace and its proposal revises the pending one. In ordered modes (sequential sessions, One session) a follow-up in the discussion whose proposal is pending runs as that job's revision and is not held by the review wait; edits from other discussions keep waiting. Reject stays an explicit action. (Replaces the SPEC-002-era rule.) |
| D12 | **The agent's working directory is the workspace copy.** Agents edit the folder they are in. Peer Spec supplies what the move out of the repository would otherwise lose: the repository's instruction files and the real repository path (REQ-105.5). |
| D13 | **Claude Code commands are a setting**, off by default, available only where Claude Code's sandbox exists (macOS, Linux). Turning it on drops `--restricted` for Claude Code turns, which lets the user's own Claude Code settings, hooks and MCP servers apply; the containment matrix shows this. The user owns that trade-off on their own machine. *Amended 2026-10-14: on by default and offered on every platform; on Windows Bash runs unconfined (see tasks.md "Scope trim").* |
| D14 | **No compatibility for pre-upgrade agent sessions.** The upgrade ends every existing agent context; the next message in a discussion starts a new one under the new policy. Pre-upgrade proposals, runs and history stay readable. |
| D15 | **Synchronization is lazy and outside the writer.** A decision only marks the workspace; the copy happens at the next turn's preparation, never under the serialized writer and never while that context's turn runs. |
| D16 | **Ask turns never publish.** Only Request edit turns (and the worker's edit jobs) derive a proposal. Edits an Ask turn made to the workspace are discarded at the next synchronization with a visible notice to the user and the agent. |
| D17 | **One pending proposal per context, and pending edits never leave review without a decision.** When a context publishes while it already has a pending proposal, the new one names it as predecessor (and so removes it from review) only if the turn's workspace carried the pending proposal's entries; a workspace reset for a context with a pending proposal is a reset to base plus those entries, never to the bare specification. Where the entries could not be carried (a moved target), the old proposal stays reviewable beside the new one and the result says so. |
| D18 | **Guest edits are all-or-nothing.** An edit that contains entries the receiving peer cannot accept is refused whole with a notice; withholding is decided when the edit is sent, from the connection's negotiated capabilities. |
| D19 | **The Claude Code commands setting applies to new contexts.** Open contexts keep the form they started with until they are started fresh; the composer says so when the setting differs from the context's form. |
| D21 | **After block acceptance the rest stays in review.** The next turn in that context starts from the specification, names no predecessor, and the proposal with its remaining blocks stays reviewable beside the new one (D17 applied to partial decisions; resolves Q1). |
| D22 | **In One session mode the worker's run is the discussion's turn** for queued messages: a message queued during the run of the job that came from this discussion waits as a follow-up for that run, and its Steer now reaches that run (REQ-110), the same as in the other modes. |
| D20 | **"Steer now" works for every provider; the follow-up list is otherwise unchanged.** *(Simplified by the user on 2026-10-13; this replaces the 2026-10-12 text, which added "this turn" and "after this turn" row kinds, Ctrl+Enter, a row-kind menu and batches. Those are removed.)* While a turn runs, Enter adds one kind of row to the follow-up list, as today: editable, removable, with the mode and model chosen when it was queued, merged and held by today's rules (SPEC-008 D42). A waiting row's existing **Steer now** action (**Send now** for a held row) sends that one message into the running turn at the agent's next opportunity (between tool calls) without interrupting the turn. A row that is never steered starts the next turn when this one ends, as today. The core defines one behaviour; provider adapters only deliver and report evidence. An installed provider session that cannot take a message mid-turn has "Steer now" disabled with the reason as its tooltip, and the row waits for the next turn. There is no interrupt-then-queue behaviour. |

### Open questions for the user

| ID | Question | Proposed default |
|---|---|---|
| Q1 | *Resolved as D21.* | |
| Q2 | Allow the agent to add or replace non-text files (images, diagrams exported as SVG/PNG) within the asset limit? | Not in this increment; refuse with a visible notice (D8). |
| Q3 | Disk budget for workspaces: maintenance may delete Synced workspaces (reproducible cache) beyond what? | Keep at most 2 GiB or 20 Synced workspaces, oldest first; a workspace with a running turn, or in `Collected` or `NeedsSync`, is never deleted while its context exists. |
| Q4 | Should Revert be offered for changes applied by another person's acceptance in a shared session? | Host only, like acceptance (SPEC-009 REQ-019.2); on a guest's replica Revert is not available. |

## Terms

- **Workspace**: a core-owned, private directory holding a copy of one specification for one agent context, with the inventory it was last made equal to (its **base**).
- **Base**: the inventory `{relative_path, digest, identity, size}` of the specification's files, recorded with the live files' identities at synchronization time, stored in the database and referencing the object store.
- **Editing-capable context**: every agent context of a specification discussion (whatever the editing mode) and the specification's worker context. Whether a context is editing-capable never changes during its life, so its grant and working directory are stable. Project-discussion contexts are not.
- **Derived proposal**: the proposal the core computes from `diff(workspace, base)` when a turn ends.
- **Entry**: one file in a derived proposal with a **kind**: `Modified` (before and after), `Added` (after only), `Deleted` (before only). A `Deleted` and an `Added` entry with the same digest are presented and decided as one **rename**.
- **Inverse proposal**: a proposal built from an applied operation's evidence with before and after swapped (`Added` ↔ `Deleted`).
- **Confined commands**: shell commands whose writes the provider's OS sandbox limits to the workspace and temporary folders.

## Requirements

### REQ-100: One workspace per editing-capable context

1. Before the first turn of an editing-capable context the core SHALL create the context's workspace under the data directory, owner-only, copy the specification's complete inventory into it (excluding `.peer-spec/`, `.git/` and the other paths the inventory walk skips), record the base, and use the workspace's specification folder as the working directory of every turn of that context, Ask turns included (D12).
2. The workspace SHALL be the only location, besides the run's scratch and temporary folders, that the agent may write. The repository, the live specification, the data directory outside the workspace, credential locations and every other read grant SHALL stay read-only.
3. The workspace SHALL be synchronized to the specification at the **start** of a turn when its state asks for it (REQ-102), and never while a turn of that context runs or while the core holds the serialized writer (D15, SPEC-007 REQ-050.1).
4. Synchronization SHALL open workspace paths without following links, replace a file by renaming a fresh copy over it (never by writing in place), refuse a workspace path whose link count is not one or that is a link, and SHALL record every path it skipped. A workspace is never hard-linked to the source; a copy-on-write clone is acceptable.
5. Capture limits SHALL apply unchanged: at most 2,000 files and 200 MiB per specification; a specification above them cannot be edited by an agent, with today's notice.
6. The base's objects SHALL be installed in the object store at synchronization and referenced by the workspace's record, so that maintenance retains them while the workspace exists.
7. A workspace SHALL survive restarts. A missing or unverifiable workspace SHALL be recreated at the next turn's preparation and the agent told; edits it held are lost and the turn's result says so.
8. Project-discussion runs (SPEC-014) SHALL keep today's behaviour: no workspace, no source copy, creation proposals through the structured result.

### REQ-101: The proposal is derived from bytes

1. When a Request edit turn (or a worker edit job, or a reconciliation turn) of an editing-capable context ends in a confirmed completion and the provider has reported the turn complete (Claude Code: its process ended; Codex: `turn/completed` received), the core SHALL compare the workspace's specification folder with the base and record one entry per changed path: `Modified`, `Added`, `Deleted`. Ask turns never derive or publish (D16); the existing publication guards stay.
2. The comparison SHALL use a derivation walk that reports every entry it skipped or excluded (links, non-text kinds, oversized files, skipped folders such as `.git`) with the reason; it SHALL NOT fail the whole walk for one bad entry.
3. Entries SHALL be checked as today: a valid specification path, no links, UTF-8 text without null bytes for `Modified` and `Added` of text kinds, at most 2 MiB per file. Excluded entries are listed in the turn's result and in the agent's next instructions (REQ-102.7). IF the remaining set exceeds 2,000 entries or 4 MiB, the turn SHALL complete with an answer and no proposal and say why.
4. A proposal with no remaining entry SHALL NOT be published (today's "proposal: null").
5. Writes to a workspace that happen outside a derived edit turn (a lingering process after derivation, or an Ask turn that edited, D16) SHALL be discarded at the next synchronization and reported in that turn's result and the agent's instructions; they are never attributed to a turn. Before a `Collected` workspace is continued, the core SHALL check that it equals its base plus the pending proposal's entries; otherwise it is synchronized and the difference reported as discarded.
6. The provider's structured result SHALL keep the answer, the optional rationale, and the reconciliation decision, and SHALL NOT carry edits or a predecessor; the output schema forbids them, so a result naming them is off-contract and refused as today.
7. The core SHALL set the proposal's predecessor itself (REQ-102.4); the agent's result has no say in it.

### REQ-102: Workspace state across turns and decisions

1. A workspace record holds a **settled state** — `Synced` (equals the specification at its base), `Collected` (a pending proposal describes its delta from the base), `NeedsSync` (a decision or an external change requires synchronization) or `Unverifiable` — and, separately, the **running turn** (a run id, or none). A turn that ends without derivation (an Ask turn, a stopped, failed or cancelled turn) clears the running turn and leaves the settled state as it was; the next turn start checks the files against that state.
2. At the start of every turn the core SHALL check the workspace against its settled state. `Synced` with matching files and a specification unchanged since base → continue. `NeedsSync`, `Unverifiable`, a changed specification, or files that differ from what the settled state says → reset: for `Collected`, to the specification plus the pending proposal's entries re-applied (REQ-102.5, D17); otherwise to the specification, which carries nothing. What differed is reported as discarded (unfinished edits of a stopped turn, stray writes) to the user and the agent. The workspace is reserved for the turn from admission, so no maintenance or other turn touches it during the reset.
3. A `Collected` workspace whose specification is unchanged since its base and whose files equal base plus the pending entries SHALL be continued as it is (D11): the turn builds on the pending proposal's changes.
4. A proposal published by a context that already has a pending proposal SHALL name it as predecessor when the turn's workspace carried the pending entries (D17), which removes the predecessor from review as today (a proposal with a successor in the same discussion is no longer outstanding). The predecessor is always in the same discussion; a worker context's pending proposal from another discussion is not a predecessor and stays reviewable. A turn whose derived entries equal the pending proposal's entries SHALL NOT publish a duplicate; the pending proposal stays as it is.
5. WHEN the specification has changed since a `Collected` workspace's base, the next turn SHALL start from the current specification with the pending proposal's entries re-applied only if every entry can be (`Modified` and `Deleted` where the target is still at the entry's before digest, `Added` where the path is absent); then the turn's proposal names the old one as predecessor. If any entry cannot be re-applied, none is: the turn starts from the bare specification, the entries that blocked it are reported to the user and the agent, and the old proposal stays reviewable beside the new one (D17). Its own conflict check runs at acceptance, as today. No merge is attempted.
6. Every outcome that ends a review (Accept, block acceptance, Reject, auto-accept outcome including already-satisfied, conflict recorded, Revert, a host decision settled on a replica, and recovery Complete, Revert or Abandon) SHALL mark the producing context's workspace `NeedsSync` and record a note in the transaction that records the outcome, whether or not a turn is running and without touching files. A running turn's proposal is derived against its own base; if its predecessor was decided meanwhile it is published without a predecessor and, when that decision was Reject, with a visible note naming the rejected proposal whose edits it may still contain; if it publishes nothing, the workspace stays `NeedsSync` so the next turn resets. After block acceptance (D21) the next turn starts from the specification and names no predecessor.
7. The next turn's instructions SHALL state what happened since the context's previous turn: files accepted, rejected, partly accepted (which blocks), reverted, excluded, discarded, re-applied or not re-applied, a recreated workspace.
8. In ordered modes the queue keeps waiting for the decision on a pending proposal before another discussion's edit runs, as today. A follow-up from the pending proposal's own discussion SHALL run as a **revision job**: a new job that supersedes the waiting job and takes its place at the head of the queue; the waiting job stays waiting until the revision publishes, then is marked superseded; if the revision publishes nothing the waiting job keeps waiting (D11). Parallel contexts keep their own workspaces and overlapping proposals are found at acceptance, as today.
9. Refining a proposal that is not the context's pending one SHALL synchronize the workspace to the specification and then apply that proposal's entries into the workspace (not the specification) before the turn: `Modified` entries only onto targets still at the entry's before digest, otherwise the turn is refused with the changed files named; the refined result names the refined proposal as predecessor.
10. A reconciliation turn (conflict policy "Reconcile overlap") SHALL get its own synchronized workspace, run with the original instructions as today, and its derived entries SHALL be confined to the original proposal's paths; any other entry is a conflict, as today for out-of-scope edits.
11. Closing a context (Start new agent context, idle rotation, compaction that ends the context, discussion deletion, specification archive) SHALL remove its workspace; a pending proposal from it stays reviewable from its evidence.

### REQ-103: Revert

1. The user SHALL be able to revert an applied proposal (accepted, block-accepted or auto-accepted) from the discussion that produced it and from the specification's edit history, while every file written by its applied operations is still at the bytes those operations wrote and every before object exists.
2. The inverse SHALL be built from the proposal's `Applied` operations' evidence composed per path in operation order (the before is the first operation's displaced state, the after is the last operation's written state and identity; `Added` then `Modified` inverts to `Deleted`), not from the proposal's base. A proposal that was already satisfied without an operation has nothing to revert.
3. Revert SHALL publish the inverse as a Pending proposal with origin `revert` naming the reverted proposal, and accept it in the same user action through the normal acceptance path. IF the operation fails or is interrupted, the inverse stays visible with the same recovery blocker as any operation; nothing is left "Accepted" that changed nothing.
4. IF a target changed after the operation, Revert SHALL be refused with the changed files named, never applied partially.
5. Revert SHALL be available to the host only in a shared session (Q4) and not on a guest's replica, and SHALL be recorded with provenance (who reverted what, when).
6. Reverting an inverse SHALL be possible by the same rule.

### REQ-104: Previewing and installing added and deleted files

1. Preview and acceptance SHALL check each entry by kind: `Modified` as today (including relocation under the conflict policy); `Added`: the target must be absent, else a conflict, except a target that is the same file (by identity, case-insensitively) as a `Deleted` entry of the same proposal; `Deleted`: the target must be at its before digest and identity, else a conflict, with no relocation. The acceptance digest SHALL cover the kind and, for `Added`, the target's absence.
2. The journalled source operation SHALL support the three kinds with the existing step kinds: `Modified` keeps today's steps; `Added` journals a folder intent/creation for each missing parent after the reservation, stages the file, installs it with the existing no-replace rename, and verifies; `Deleted` moves the original aside into the operation's staging folder with the existing move-aside steps, verifies absence, and settles by removing the moved-aside original with the staging folder. `Added` and `Deleted` never use the platform's replacement strategy; verification and the classification of an interrupted operation SHALL judge each file by its kind's expected end state (`Added`: installed, no original; `Deleted`: original moved aside, target absent). No new step kinds are added.
3. `Deleted` entries SHALL be installed before `Added` entries, so a rename that differs only by case works on case-insensitive filesystems.
4. Revert within recovery SHALL restore every kind with the existing revert steps: originals moved back for `Modified` and `Deleted`; an installed `Added` file moved back to its stage slot, never unlinked.
5. The classification of interrupted operations (SPEC-007 REQ-049, SPEC-008 design §4.5) SHALL cover the new shapes on both platforms: no file changed → Failed; every file installed and verified → Applied; otherwise Recovery required with Complete, Revert and Abandon. Created folders do not count as a changed file.
6. Folders are created only through journalled steps and never removed by the core.
7. A block is one file for `Added` and `Deleted` entries and one pair for a rename; block acceptance of only half of a rename SHALL be refused. Reject stays whole-proposal, as today.

### REQ-105: Provider grants, commands and instruction files

1. Every turn of an editing-capable context SHALL run with the same grant and working directory for the context's whole life (the workspace's specification folder), so continuity boundaries stay stable across Ask and Request edit turns.
2. Codex turns SHALL have the workspace specification folder as the only non-temporary `write` entry of the `peer-ask` profile; network off; the sandbox required as today (elevated on Windows). The per-session enforcement probe SHALL assert that a workspace write succeeds and that writes to the live specification, the repository and the data directory outside the workspace are refused.
3. Claude Code turns SHALL have Edit and Write enabled and confined to the working directory by explicit permission rules (deny rules for the repository root and the other readable roots, never for the workspace's ancestors), `--restricted` kept by default, telemetry and error reporting off, `--bare` and `--dangerously-skip-permissions` never passed. Claude Code without commands cannot delete or rename files; the agent is told.
4. A setting **Allow Claude Code to run commands** (Settings › Agent › Safety, off by default) SHALL be offered only where Claude Code's sandbox exists (macOS, Linux). WHILE it is on, new Claude Code contexts run with Bash and the sandbox confined to the workspace and temporary folders, without `--restricted`; open contexts keep their form (D19); the containment matrix SHALL show that the user's Claude Code settings, hooks and MCP servers then apply (D13). *Amended 2026-10-14: on by default, every platform, unconfined on Windows; see tasks.md "Scope trim".*
5. Because the working directory lies outside the repository, every turn's instructions SHALL include the repository's instruction files found on the path from the repository root to the specification (`AGENTS.md`, `CLAUDE.md`, bounded as today's prompt inputs) as instruction text, never as files in the workspace, plus the real repository path and the real specification path; `{{specification_path}}` resolves to the workspace path and `{{repository_path}}` to the repository.
6. Every turn's instructions SHALL state that the working directory is a private copy, that changes are collected after the turn, which editing means exist (edit tools; confined commands), that helper files belong in scratch, and SHALL NOT ask for diffs, patches, digests or edit lists.
7. The containment policy version, the Codex boundary and the Claude Code contract version SHALL change; the matrix property "writes only to scratch" becomes "writes only to its workspace".
8. A turn whose provider refuses the grant (unsupported version, missing sandbox) SHALL be refused visibly before any process starts, as today.

### REQ-106: Guest edits (SPEC-009)

1. A guest's derived proposal SHALL travel as today's wire edit extended with an optional entry kind: `Modified` (base digest, after text; the kind field is omitted so older peers decode it), `Added` (after text, no base), `Deleted` (base digest, no text).
2. Added and deleted entries SHALL be negotiated as an optional protocol capability. When the edit is sent over a connection whose peer lacks it (checked when the outbox drains, not when the edit was submitted), an edit containing such entries SHALL be refused whole on the sending side with a notice to the guest (D18); nothing is dropped silently, nothing is applied in part, and no version bump refuses older peers.
3. The host SHALL check every entry against its current files (base must match, an `Added` path must not exist) and refuse the whole edit as stale when any check fails, as today.

### REQ-107: Review, history and storage in the desktop app

1. The review surfaces (inline in the document, the suggestion cards, the full review dialog, the editing-jobs changes view) SHALL show `Added` files as whole-file additions, `Deleted` files as whole-file removals, and a rename as one block with both names, each acceptable as a block; Reject stays whole-proposal.
2. An `Added` file SHALL be reviewable without a document tab for it; accepting it SHALL offer the new document. A `Deleted` file's tab SHALL show the pending removal and close on acceptance; anchored discussions on a deleted document become detached with the existing notice; a rename moves them to the new path.
3. An applied proposal SHALL show Revert where it is listed (discussion thread, shared thread, edit history), enabled only while REQ-103.1 holds; the tooltip SHALL say why it is disabled, from the core's reason.
4. The turn's result SHALL list excluded and discarded files with their reasons.
5. Storage and diagnostics SHALL show an "Agent workspaces" category with its size; maintenance follows Q3.
6. No per-edit approval prompt from a provider SHALL be shown; the interface has no control for it.

### REQ-108: Compatibility and storage

1. Proposal evidence SHALL gain entries with kinds. Old evidence (`replacements`) SHALL read as `Modified` entries. New evidence SHALL use a new digest domain under the existing `digest-v2` encoding; old rows keep their domain and verify unchanged.
2. The database schema SHALL be upgraded transactionally from the previous version in one step, before run recovery, preserving every proposal, operation and receipt; older builds cannot open upgraded state. The upgrade SHALL end every existing agent context (D14) with a recorded reason; queued editing jobs stay queued and run under new contexts; jobs waiting for review keep waiting and their proposals stay reviewable; runs still recorded as running are interrupted by the usual recovery under their closed contexts.
3. Workspaces SHALL live under the data directory, owner-only; their records SHALL store relative paths and the root identity, never absolute paths.

### REQ-109: macOS kept in step (best-effort)

1. The macOS paths of this specification SHALL be written with the Windows ones, not left for later: the
   `Added`/`Deleted` steps on the atomic-exchange path, the Codex workspace grant under Seatbelt, and Claude Code's
   Bash sandbox settings (REQ-105.4).
2. No `cfg(target_os)` outside `platform/` (SPEC-008 ADR-006, `scripts/check-platform-boundary.py`); capability facts
   such as "a command sandbox exists" come from `platform`.
3. Tests for the macOS paths SHALL be written with the Windows ones; where they cannot build or run on the
   implementing host, the tasks evidence SHALL say "written, not run" and give the exact macOS command.
4. FFI changes SHALL be additive and the Swift app SHALL keep compiling with minimal adaptation (new enum cases
   handled, new calls exposed), unverified here; the bindings are regenerated by `build-app.sh` on macOS.

### REQ-110: Steering and follow-ups during a workspace turn

1. WHILE a discussion's turn runs (in One session mode: the worker's run of this discussion's job, D22), Enter SHALL queue the composer's message as a follow-up exactly as today (SPEC-008 D42): an unposted, editable, removable row with the mode and model chosen when it was queued, merged and held by today's rules. There is one kind of row; no key, label or menu distinguishes when it is delivered. With no turn running, Enter sends as today.
2. A waiting row's **Steer now** action (**Send now** for a held row, as today) SHALL send that one message, and only it, into the running turn at the agent's next opportunity (between tool calls); the turn is never interrupted for it. The message is posted to the transcript at that point and the row leaves the list only once delivery is evidenced (REQ-110.4); until then the row stays in the list shown as sending. A row that is never steered is not changed by this requirement.
3. When the turn ends, rows still waiting SHALL be delivered as follow-ups are today: the first waiting row starts the next turn (in ordered modes as the revision job, REQ-102.8) after the turn's proposal was derived; Holds (stop, failure, a pending agent question, restart, a refused delivery) apply unchanged, and a held row is never sent automatically.
4. The behaviour SHALL be the core's and identical for every provider; an adapter only delivers one message and reports delivery evidence. Codex delivers in-turn as today (its acknowledgement is the evidence); Steer now SHALL work reliably for Codex (T14 reproduces and fixes the user-reported problems). Claude Code delivers the message as one user message with a uuid and `priority: "next"` on its streamed input (verified on 2.1.293: read at the next tool boundary, merged with other unread messages, reported in the turn's `result.user_message_uuids` and in per-message `command_lifecycle` events); the `started` lifecycle event is the evidence. A message still only `queued` when the turn's `result` arrives SHALL be cancelled through the session's cancel-queued control where advertised and its row returns to the list as a waiting row; only an unconfirmed cancel, or a lifecycle that completes after `result`, is recorded `Uncertain` and never re-sent. A session whose `system/init` capabilities lack message lifecycle reporting (`msg_lifecycle_v1`) SHALL have Steer now disabled with the reason as its tooltip, and the row waits for the next turn.
5. Queued messages do not change the workspace rules: edits made before and after a delivery belong to the same turn and are derived together when the turn ends (REQ-101); the agent may undo or redo its own workspace edits in response. A turn stopped after a delivery is handled by REQ-102.2.
6. Steering templates and the `{{specification_path}}` variable SHALL resolve to the workspace path like every other turn input (REQ-105.5).
7. Queued and delivered message text SHALL never enter diagnostics, as today.

## Acceptance scenarios

| ID | REQ | Given | When | Then |
|---|---|---|---|---|
| SCN-307 | 100, 101 | A specification with `design.md`; a Request edit turn | The agent edits `design.md` with its own tool and creates `adrs/004-x.md` | One proposal with a `Modified` and an `Added` entry; the live specification is unchanged until Accept |
| SCN-308 | 101, 105 | A Codex turn | The agent runs a Python script that rewrites `tasks.md` in the workspace | The proposal has a `Modified` entry for `tasks.md`; nothing outside the workspace changed |
| SCN-309 | 105 | A Claude Code turn with the commands setting off | The agent tries to delete a file | It has no Bash; the instructions said deletion needs commands; it edits with Edit and Write |
| SCN-310 | 101 | A turn ends | The agent wrote `diagram.png`, a helper `fix.py`, and edited `requirements.md` | The proposal has the `Modified` entry; the result lists `diagram.png` and `fix.py` as excluded with reasons |
| SCN-311 | 102 | A pending proposal from a context, specification unchanged | The user posts a follow-up in that discussion | The proposal stays pending; the turn continues on the same workspace; its proposal names the pending one as predecessor, which leaves review |
| SCN-312 | 102 | A pending proposal from a context | The user rejects it and posts again | The workspace is synchronized at the turn's start; the instructions say the proposal was rejected |
| SCN-313 | 102 | A pending proposal with `Added adrs/004-x.md` and a `design.md` block | The user accepts only the `design.md` block, then posts again | The next turn starts from the specification and names no predecessor (D21); the old proposal's remaining `adrs/004-x.md` block stays reviewable beside the new proposal; the instructions say which block was accepted and which still waits |
| SCN-314 | 103 | An auto-accepted proposal, targets untouched since | The user chooses Revert | An inverse built from the operation's evidence is applied; the files are at their before bytes; history shows both |
| SCN-315 | 103 | An accepted proposal; the user then edited one target | The user chooses Revert | Revert is refused and names the changed file; nothing is changed |
| SCN-316 | 104 | A proposal with `Deleted adrs/001.md` accepted on Windows | The process is killed between move-aside and settle | Recovery shows a blocker with Complete, Revert and Abandon; Revert restores the file |
| SCN-317 | 104 | A proposal with `Added notes.md` | A file `notes.md` appeared in the specification before acceptance was admitted | Acceptance is refused as a conflict; no file is overwritten (a file appearing after admission is a recovery blocker, as today) |
| SCN-318 | 106 | A shared session, both peers with the capability | The guest's turn adds a file | The host sees a proposal with an `Added` entry and accepts or rejects it |
| SCN-319 | 100 | A context with a workspace | The app restarts and the workspace folder is gone | The next turn recreates it from the specification and tells the agent |
| SCN-320 | 108 | A data directory from the previous schema with proposals and open agent sessions | The app opens it | Proposals open and review as before; the next message in a discussion starts a new agent context with a notice |
| SCN-321 | 109 | A proposal with `Added` and `Deleted` entries on macOS | Accept | The atomic-exchange path installs and removes through the existing journal steps; recovery after a kill between steps classifies as on Windows (written, run on macOS) |
| SCN-322 | 105 | Claude Code on macOS with the commands setting on | The agent runs a script that writes inside the workspace and one that writes to the repository | The first succeeds and shows in the proposal; the second is refused by Claude Code's sandbox (written, run on macOS) |
| SCN-323 | 102 | A pending proposal; the user then edited the specification | The user posts again | The old proposal stays pending; the turn starts from the current text; the instructions say so |
| SCN-324 | 101 | A turn's workspace was derived | A lingering script writes to the workspace afterwards | The next turn's continuation check finds the workspace differs from base plus entries; it is synchronized and the write reported as discarded; no proposal carries it |
| SCN-325 | 102 | Sequential sessions; discussion A's edit job waits for review; discussion B's edit is queued | The user posts a follow-up in A | A's turn runs as the job's revision and its proposal replaces the pending one; B keeps waiting |
| SCN-326 | 101 | A context with a workspace | An Ask turn edits a file despite its instructions | No proposal is published; the next synchronization discards the edit and the result and the next instructions say so |
| SCN-327 | 110 | A Request edit turn running; two follow-up rows queued | The user presses Steer now on one of them | That message reaches the running turn at the agent's next tool boundary, appears in the transcript at the delivery point and leaves the list; the other row stays waiting; the turn's single proposal reflects the steered message |
| SCN-328 | 110 | A Claude Code turn running on a session without message lifecycle reporting; a row queued | The user looks at the row | Steer now is disabled with the reason as its tooltip; the turn is not interrupted; when it ends the row starts the next turn |
| SCN-329 | 110 | A turn running with two waiting rows, neither steered | The turn ends | The proposal is derived first; then the first row starts the next turn in the same context as today; the second waits for that turn |
| SCN-330 | 102 | A pending proposal with an `Added` file; the user stops the next (revision) turn midway | The user posts again | The workspace is reset to base plus the pending entries; only the stopped turn's unfinished edits are reported as discarded; the pending proposal is still in review |
| SCN-331 | 102 | A pending proposal that edits `design.md` and adds `adrs/004-x.md`; the user then edited `design.md` | The user posts again | The turn starts from the bare current text (no entry re-applied, since `design.md` moved); both blocked and skipped entries are reported; the old proposal stays reviewable beside the new one and no predecessor is named |
| SCN-332 | 102 | Sequential sessions; A's job waits for review; the revision turn runs and publishes nothing | The turn ends | A's job keeps waiting; B's queued edit still waits behind it |
| SCN-333 | 110 | One session mode; the worker runs discussion A's edit | The user queues a message in A and presses Steer now on it | The message reaches the worker's run; the same in B only when B's job is the one running (D22) |
| SCN-334 | 110 | A Claude Code turn; a steered message was written just before the turn's `result` and never `started` | The turn ends | The message is cancelled through the session's cancel-queued control and returns to the list as a waiting row that starts the next turn; nothing is posted as delivered |

## Out of scope

Three-way merge; implementing a specification in a repository worktree; binary assets from the agent (Q2); unifying
creation proposals with the workspace; the Swift app's new review screens (its FFI inputs are in scope); new
providers; keeping pre-upgrade agent sessions usable (D14).
