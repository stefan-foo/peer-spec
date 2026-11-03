# SPEC-035 Agent access and tools: requirements

Status: in progress. The user approved the proposals on 2026-11-03 and asked for implementation to start at once
("You do not need my approval"). This spec builds on SPEC-034; where they conflict, this one wins.

**Sources:**

- the pages [design/proposal.html](design/proposal.html) (Q1–Q5) and [design/simplify.html](design/simplify.html) (X1,
  N1–N13, A1–A12);
- the memos and research in [evidence/](evidence/).

**Principles:**

- People and agents should both find the app simple, in the way Apple's apps are.
- Nothing is forced on anyone, and nothing is bloated.
- No helper text: no captions, explanatory subtitles or "Press X to…" lines. Tooltips and screen-reader labels are fine.
- The Design feature and extensions are first-class users of everything below.

## Decisions

### D1 Access

**One choice** replaces approval modes, Auto review, the Claude Code commands switch and automatic acceptance of edits. It
has three levels:

- **Review changes** (the default for a new store): the agent edits a private copy. You accept or reject its proposal.
- **Edit automatically**: the agent edits your files directly, in place. See D5.
- **Full access**: like Edit automatically. In addition, writes outside the project and commands are allowed without
  cards. A blocked action fails, and the agent is told.

**At every level:**

- The agent reads anywhere except credential paths and Peer Spec's store.
- Web access stays a separate switch.
- Peer Spec's own tools and extension tools never ask.

**Provider mapping** (each provider enforces the level itself):

- **Codex:** Review changes and Edit automatically keep today's Ask profile. Full access uses `approval_policy = "never"`
  with the working folder writable (the probe found a read root with writable roots works; a writable root fails on
  Windows). Writes outside the writable roots therefore fail and the agent is told, rather than being allowed.
- **Claude Code:** `default` mode with Edit allowed on the working folder, Bash allowed only where sandboxed, and the credential
  deny rules always on.
- **OpenCode:** `FileAuthority` reads anywhere. At Full access it writes anywhere except the denied paths, and the shell is
  allowed.

### D2 Per discussion, and how new discussions start

**Per discussion.** Access, model and reasoning are chosen from chips in the composer and belong to the discussion.
Changing them never affects another discussion.

**New discussions** start with the last choice. Full access is the exception:

- Full access picked in a discussion does not carry over.
- It seeds new discussions only when it is chosen in Settings › Agent › Access.
- Settings shows the same seed values as the composer.

**Changes take effect on the next turn,** and a running turn finishes at its level. What the agent keeps:

- Most changes keep the agent's context and its prompt cache: Edit automatically ↔ Full access, the model, and the
  commands allowance.
- Reasoning on Claude Code restarts with `--resume`, which keeps the transcript.
- Moving between Review changes (a private copy) and the in-place levels changes the working folder, so it replaces the
  context and replays the discussion through `continuity::for_extension_boundary`.

### D3 Commands without a sandbox

This applies to Claude Code on Windows and to OpenCode.

- **At Review changes and Edit automatically:** an approval card offers Deny, Allow and **Allow for this discussion**. The
  allowance is a discussion flag, read per request; the composer's Access menu shows it as a checked row, **Commands
  allowed**, and choosing that row turns it off.
- **At Full access:** commands run.
- **"Allow all" is removed.**

### D4 Migration

Stored settings are upgraded once, and the owner's own store must keep opening.

- **`settings.toml`:**
  - `[provider.*] approvals`, `auto_review` and `commands` are ignored when read and absent after the next save.
  - The new key is `[agent] access`.
  - An old Full access becomes Review changes.
- **`agent-edits.json`:** read once. `automatically_apply: true` becomes Edit automatically, and the file is removed.
- **Schema upgrade** (transactional, the next version):
  - `composer_preferences` gains `access` and `commands_allowed`.
  - The per-discussion and per-specification `automatically_apply_edits` values migrate into `access`, and both fields are
    removed.
  - Conflict-handling columns or settings are dropped.
  - The feature doc notes that older builds cannot open the upgraded store.

### D5 Edit automatically: edits in place, with Undo

This follows Claude Code, Cursor, Cline, T3 Code, Aider and OpenCode. See `evidence/in-place-rollback-research.md`.

**Snapshot and record.**

- Before an in-place turn, the core snapshots the files the turn may change: the specification folder or the working folder,
  with ignored and dependency folders excluded and bounded like Codex's ghost snapshots. The snapshot goes into the object
  store, with no Git needed.
- After the turn, the core compares the folder with the snapshot, which also catches changes made by commands. It records
  one **turn change** (the files and their before and after objects) and appends local history entries.

**Validation.** The extension validators run after the turn. Problems start an automatic fix turn (`agent::corrections`)
from the findings.

**Undo.**

- **Undo** reverses the whole turn change; **Undo** on a single file reverses that file.
- A file whose current content is no longer the agent's version is not overwritten. Peer Spec asks about it: Keep mine or
  Restore.
- Undo goes through the journaled file replacement that own changes use, and it is itself recorded in local history.

**What goes away, and the limits.**

- Nothing is held any more: deletions, renames and large changes are covered by Undo.
- Edit turns that change the same specification in place run one at a time. Parallel edits stay available with Review
  changes, where each agent has its own copy.
- Stop leaves a partial turn change, which is still recorded and can be undone.

**Known limits** (from the pre-merge review, 2026-11-03; follow-up work):

- A person's own edits to the same files during an in-place turn are counted in the turn change, so Undo reverses them
  too.
- If the app exits during an in-place turn, the turn change is not recorded on restart; the edits stay in the folder and
  are reachable through Version history only where local history recorded them.
- The snapshot covers the specification folder. Edits an in-place turn makes elsewhere in the repository (allowed at Full
  access, asked at Edit automatically) are not part of the turn change.
- When a turn change cannot be recorded, the run shows an error instead of an Undo.
- The tool server's bearer token is passed on the Codex and Claude Code command lines (the local trust model accepts
  this; a configuration file would avoid it).

### D6 Removed

- **Approvals and acceptance:** `ApprovalMode` and its interface; Auto review; the Claude Code commands switch;
  `agent-edits.json` and `AgentEditPreferences`; per-specification auto-accept; "Allow all"; `Reads::Roots` and
  `reading_anywhere`.
- **Conflict handling** (A3): the three merge policies are removed. A change that overlaps another always comes to the
  person for review.
- **Held changes** for in-place turns.
- **The SPEC-034 look-again machinery**, once D7 lands: the `design_checks` table, the "How it looks" message, the
  automatic second turn and the look-again switch.

### D7 Peer Spec's tools reach agents through one MCP server

This follows `evidence/tools-architecture-memo.md`.

- **The server:** the core serves `POST /mcp` on `127.0.0.1` with a bearer token per provider process or session. It is added
  to every provider's standard MCP configuration under the name `peerspec`. It is bound at the first turn that offers tools,
  never by a view.
- **Probes first:** three short probes, one for Codex, one for Claude Code and one for OpenCode 1.x.
- **The first tool is `look_at_design`.** It renders a design screen and returns the image. The transcript shows **Viewed an
  image** with a clickable thumbnail.
- **Extension servers** stay stdio servers. Their root follows the working folder.

### D8 The change card and the review page, the way other apps show them

These follow the reference patterns of the Codex app review pane, Cursor, Claude Code desktop and GitHub.

**The change card.** One compact card per turn change or proposal:

- **Header:** "N files changed" and `+a −d` for the turn, with the main actions on the right. For an in-place change these are
  **Undo** and **Review**; for a proposal, **Accept**, **Reject** and **Review**.
- **Rows:** one per file (up to a few, then "N more"). Each shows the file icon, the name with a dimmed folder, `+a −d`, and
  a mark for added, deleted or renamed. Clicking a row opens the review page on that file.
- **No captions.**

**The review page.**

- **Layout:** a file list on the left (`+a −d`, state, the count of what is left to review) and the diff on the right.
  Unified is the default, side-by-side is a toggle, and unchanged regions are folded.
- **Actions:** per-file actions (Undo, or Accept and Reject for a proposal); whole-change actions in the toolbar; keyboard
  navigation between files and changes.
- **Visual files:**
  - Design files have a **Preview** toggle that shows before and after renders.
  - Extension files offer their extension's viewer for before and after, when the
    extension provides one; otherwise the text diff.
- **The same page serves every source of change:** proposals, in-place turn changes and Version history.

### D9 Simplifications

**Do:**

- N1 Home count line; N2 start placeholder; N3 document bar duplicates; N4 top-left app menu; N6 navigator header; N7 pins;
  N9 Share button and its helper lines; N10 project page path and empty line; N11 dialog captions; N12 reader placeholders;
  N13 one Discussions filter menu.
- A1 composer placeholder; A2 one-session label; A3 Agent settings (Access plus "Let others talk to my agent"; conflict
  handling and default mode removed); A4 agent modes in one place without descriptions; A5 section subtitles; A6 coaching
  lines; A7 info popovers; A8 provider panel; A9 Models page; A10 prompt preview; A11 failure row and duplicate status; A12
  silent To switch and steering folded into the request's actions.

**Keep:**

- N5, the Files view.
- N8, the specification switcher.

### D10 Extensions

- **Extensions work at every Access level.**
  - Their caches stay outside the grant.
- **Their agent notes** in `plugin.toml` no longer promise acceptance gates that exist only at Review changes. The new
  wording: "Peer Spec checks the file after your change and reports errors".

### D11 Instructions in place of prompt templates

**Today** (user, 2026-11-03: "maybe like hooks… for now adding a prefix for the prompt is enough"), Settings › Prompts edits
three wrapping templates (`ask`, `request_edit`, `steer`, each holding `{{comment}}`) and the prompt refiner's instructions.
They default to passing the message on unchanged.

**The replacement** follows the common pattern of Codex custom instructions, Claude Code's appended system prompt and
Cursor's user rules:

- **One field.** Settings › Agent has **Instructions**, a multi-line field. Its text is sent ahead of every message to the
  agent: requests, `/ask` and steering.
- **Visibility.** It is not shown in the transcript; a request's details show what was sent.
- **Prompt cache.** It is part of each message rather than of the launch instructions, so it never invalidates the provider's
  prompt cache. A change applies from the next message.
- **Scope.** Project-specific instructions stay where the agents already read them: `AGENTS.md` and `CLAUDE.md`.

**What goes:**

- the Prompts page;
- the three templates;
- the editable refiner instructions (the refiner keeps its built-in ones);
- the draft and dirty guard that only that page used.

**Migration:**

- If `prompts.json` holds a customised `request_edit` template, its text with `{{comment}}` removed becomes the
  instructions.
- Otherwise the instructions are empty.
- The file is then rewritten as `{"instructions": "…"}`.

**Later, if needed:** hooks (programs run before a request) can be added. They are not part of this specification.

### D12 Inline design recommendations

The user asked (2026-11-03) for options like Claude shows them: when you ask for an open-ended visual change, such as
"redesign this button", the agent answers with two to four inline options. Their previews are rendered in the design's own
context, with its styles and the selected element at its real size. Choosing an option applies it. Precise requests are
still edited directly; nothing is forced. This builds on the SPEC-034 D10 options block.
