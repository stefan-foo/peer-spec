# SPEC-035 tasks

The branch is `feature/SPEC-035-agent-access-and-tools`. It was cut from the SPEC-034 feature branch; SPEC-034 will be
merged into it again once its validation finishes.

## Lane rules

- Every lane works in its own worktree, with its own `npm ci --ignore-scripts` and its own
  `PEER_SPEC_TARGET_DIR=%LOCALAPPDATA%\pst-<lane>`. Never use junctions.
- Interface lanes run only `npm run typecheck`.
- Only one lane at a time builds Rust or runs cargo or e2e.
- All other validation happens in one session after the implementation.

## Tasks

| ID | Task | Decisions | Lane | State |
|---|---|---|---|---|
| T1 | Interface simplifications that need no core change | D9 (except A3 and A8's Access parts) | ui-simplify | done (typecheck only) |
| T2 | Change card and review page redesign, with preview for designs and extension files; failure row (A11) | D8, D9 A11 | ui-changes | done (typecheck only) |
| T3 | Core Access: type, settings, discussion preferences, migration and schema, provider mapping, commands allowance, approval cards, removals; bindings | D1–D4, D6 | core-access | done (core suite 2040 passed) |
| T4 | Core in-place turns: snapshot, turn change, Undo for a turn and a file, validators after the turn, one in-place edit turn per specification | D5, D10 | core-inplace | done except per-file Reject and extension previews (see hand-off); core and vitest ran, e2e not run |
| T5 | Access interface: composer chip, Settings › Agent, removal of the approval interface and conflict handling, Undo wiring into T2's card and page | D1–D3, D5, D6, D9 A3 and A8 | ui-access | done: Access chip, Settings › Agent (Access, Instructions, Other people), `ComposerState.access` and `commands_allowed`; core and vitest ran, e2e scenarios updated and not run (Undo wiring was T4) |
| T6 | MCP server, probes, `look_at_design`, "Viewed an image" row, removal of the look-again machinery | D7 | core-tools | done: probes (`evidence/mcp-probes.md`), the `peerspec` server for Claude Code, Codex and OpenCode ACP, the tool with stored pictures (schema 48), the row with its thumbnail, look-again removed; core, desktop, bindings, typecheck and vitest ran; scenario `design-look` written, not run (see T6 notes) |
| T7 | Add-on notes and scenarios | D10 | with T4 and T5 | wording done with T4 (`plugin.toml` notes, add-on READMEs, PROTOCOL, DESIGN, extensions.md); scenarios for T8 |
| T10 | Instructions in place of prompt templates (core and Settings) | D11 | with T5 | done: `prompts.json` holds `{"instructions"}` with migration on open, prepended to requests, `/ask` and steering; the Prompts page, the draft machinery and the refiner's editable instructions are removed; core and vitest ran, e2e not run |
| T9 | Git branches in one popover (no separate dialog) | user request 2026-11-03 | ui-git | done (typecheck only) |
| T13 | Inline design recommendations: option previews rendered in the design's context; choosing one applies it | D12 | design-options | done (typecheck only) |
| T14 | Extension before/after previews on the review page | D8, coordinator decision after T4 | ext-previews | done: viewers in review mode (`review_viewers`, `plugin_review_request`, manifest `preview_methods`); core `plugins::` (42), vitest and packager tests ran; scenario `review-extension-preview` written, not run (see T14 notes) |
| T8 | Validation, docs, review, merge | all | main session | validation done 2026-11-03 (`evidence/validation-2026-11-03.md`); review of the core applied; merge pending |

## Hand-offs between lanes

**From T2** (`spec035/ui-changes` dac9f646, typecheck only):

- **For T4 (core):**
  - Per-file Undo and per-file Reject commands. `FullReviewDialog` already has an `onUndoFile` hook for them.
  - Extension preview needs a core command that returns the viewer for a path, and a way for `plugin_request` to answer
    with a proposal's before and after content.
- **For T5:** wire `onUndoFile` to the per-file Undo command.
- **For T8:** check that the transcript still covers the "Applying changes" and "Waiting for approval" states, now that the
  run-area status line is gone. Also check `CreationReviewDialog` and `JobChanges` visually.

**From T9** (`spec035/ui-git` 06c1c195, typecheck only):

- **For T8:**
  - Run `repository`, `visible-specifications` and `navigator`.
  - Run vitest on `src/features/repositories` and `src/features/palette`.
  - Check the popover in screenshots `00`, `04`, `05`, `09` and `10`.
  - Check that the ContextMenu key doesn't open a native menu.
  - Check where the popover lands when the navigator is hidden.

**From T5 and T10** (`spec035/ui-access`; core, bindings, typecheck and vitest ran, no app build, no e2e):

- **For T8:**
  - Run e2e `settings` (Agent page: Access pop-up, no Prompts page, no default agent mode), `agent-instructions` (Instructions
    field saved on blur, a third turn's Prompt part holds them), `opencode-approval` (Allow for this discussion, the Access
    chip's Commands allowed row), `settings-page`, and look at `model-menu-frame` and the composer scenarios: the Access chip
    adds one chip left of the model chip, so the control row wraps earlier in a narrow panel.
  - Check the Agent page, the Access chip's menu and the Full access tint in light and dark.
- **Decisions made:**
  - The composer reads the effective access from the core (`ComposerState.access`, `commands_allowed`); the interface holds
    no rule for "follows the seed".
  - `prompts.json` migrates when a store opens; the limit is 64 KiB, the limit the templates had, so every customised
    template migrates.
  - Automatic fixes of validator problems send their own prompt, without the person's instructions.
  - The refiner's file `prompt-refinement.json` is version 3 (model only); version 1 and 2 files keep their model and lose
    their instructions when read. `discover_refinement_skills` and `preview_agent_prompt` are removed.
  - `SettingsArea::Prompts` is renamed `Instructions`.
- **Known limits:**
  - A composer that sends a preference save while an approval card turns on the allowance in the same moment can turn it
    off again; the session adopts the core's answer before it saves, so the window is small.
  - A `{{repository_path}}` or `{{specification_path}}` in a migrated template stays as literal text.

**Second opinion on the removals** (Fable, 2026-11-03, while the owner was away). Items 1–11 stay removed, and conflict
handling goes ahead.

- **Restored:**
  - the "Applying" heading on the work line;
  - the "Read only" tooltip;
  - "Nothing needs your attention" in the agent status popover.
- **For T8:** check that the composer still says when no provider can answer, since the "No provider is on" notice is gone.
- **For the owner, optional:** a small after-thumbnail on design file rows of the change card. It is not needed, because
  Design mode shows the result in place.

**From T4** (`spec035/core-inplace`; core, desktop bindings and vitest ran, no app build, no e2e):

- **For T5:**
  - The card's Undo, the review page's Undo all and per-file Undo, and the Keep mine / Restore question are wired
    (`RevertButton`, `FullReviewDialog`, `UndoQuestionDialog`, `DiscussionReview.undo`). The Access chip and Settings row
    remain T5's.
  - Per-file Reject of a pending proposal is not done: it needs a decision on how a partly rejected proposal is
    recorded (a revision without the file, or a per-file decision record), which touches persistence.
  - Extension previews are not done. Viewers already come with `DocumentEntry.viewer`; what is missing is a host route that
    answers a review-mode viewer's `plugin_request` read-only with the change's before or after text, and the review page
    mounting the viewer twice.
- **For T8:**
  - Run `change-card-auto-accept` (rewritten: deletion applied in place, Undo restores it), `design-result` (Applied chip
    now Undo of the turn change), `extensions` and `agent-edit`.
  - Check that the fake Codex writes into the specification folder at Edit automatically (its working directory is the
    turn's working folder).
  - Known limits: a person's own edit during an in-place turn counts as the agent's; no crash recovery of an in-place
    turn's change (the folder keeps the edits, Version history has them); a turn waiting for its specification holds a
    provider slot; a case-only rename on Windows cannot be undone; the run is Completed shortly before its turn change
    is published.

**From T13** (`spec035/design-options`, typecheck only):

- **For T8:**
  - Regenerate `renderer/protocol.json` (new `data-ps-option-context` and `maximumOptionContextBytes`): set
    `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1`, then `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol`.
    The renderer needs it before previews get their design context.
  - Run `pwsh scripts/test-core.ps1 -p peer-spec-core option_previews`, `options_block`,
    `an_option_choice_is_sent_once`, `a_design_discussions_option_previews_show_in_the_designs_context`,
    `an_open_ended_request_may_be_answered_with_options`, `peer_tokens` and `reader::`.
  - Run e2e `design-options` (new) and `options`; check screenshots `01`–`04` of both.

## T3 notes

**Interim semantics until T4 and T5.**

- **Edit automatically** still uses the automatic application of the proposal. Any error, or an affected file edited since the run started, leaves the change for review. In-place edits with Undo (D5) are T4.
- The composer has no Access menu yet; `Composer.tsx` carries a `T5:` marker where it goes. The seed has host commands (`access_seed`, `save_access_seed`) but no Settings row.
- **Codex Full access** is `approval_policy = "never"` with Codex's writable roots and the deny entries kept. Codex's sandbox still keeps the repository read-only and writes inside its roots; Codex never writes elsewhere, even at Full access.
- **Claude Code** gets Bash in every workspace turn, with no allow rule. Without a sandbox (Windows), each command reaches `can_use_tool` and is decided by the discussion's access and allowance. With a sandbox (macOS), only sandboxed commands run.
  - In a project discussion, the write hook leaves a write outside the project undecided (an empty response), so that Claude Code asks through `can_use_tool`. This is covered by a unit test only, not with a real Claude Code.
- `WorkspaceOwner::Reconciliation` stays as a legacy owner name. Older rows may still name it; it is never current.

**Codex probe** (codex-cli 0.160.0, Windows, on disposable folders):

- A `:root = "write"` profile fails with a sandbox setup error.
- `:root = "read"` with writable roots and `approval_policy = "never"` works.
- Danger-full-access is therefore not used.

**Migration.** Schema 46 → 47 moves the stored edit approval into `access`; see `docs/features/agent-and-proposals.md#access`.

- Removed settings keys are ignored and gone after the next save.
- `agent-edits.json` is adopted once and then removed.
- `navigator_pinned` and `inline_chat_rail_docked` were not removed: the interface still reads and saves them (`useWorkspaceLayout.ts`).

**Left for T5.**

- The e2e scenarios that drive removed controls need updating:
  - `opencode-approval` (Allow all);
  - `settings` (the Approvals pop-ups);
  - `conversation-steps.mjs` and `design-result` (`save_specification_automatic_edit_approval`);
  - `fake-provider.mjs` (Auto review policy).
- `composer-approvals` was deleted.
- Activity's **Options** dialog was removed: Conflict handling was its only setting.

**Coordinator decisions after T4** (2026-11-03):

- **Per-file Reject of a pending proposal is dropped.** Accepting whole files or passages on the review page, then Reject
  for the rest, already gives the same result. Adding it would mean a new persistence contract for partly rejected
  proposals, with no visible gain.
- **Extension before/after previews on the review page become T14**, after T5. The work is a host route that answers a
  review-mode viewer's `plugin_request` read-only from the change's before and after objects, plus the review page
  mounting the viewer for each side (the viewer is already `DocumentEntry.viewer`).
- **Known limits of in-place turns, recorded for T8:**
  - The person's own edits during the turn are attributed to the agent.
  - A crash during a turn records no turn change; local history still has the edits.
  - Variations at in-place access replace the context twice.
  - Case-only renames on Windows refuse Undo.
  - The two `ProvidersPage.test.ts` failures (T1) go to T5.

**Coordinator note after T5:**

- **For T8:**
  - Run `cargo check -p peer-spec-ffi`; the macOS Swift and FFI files still mention the removed prompt calls.
  - Check the Access chip layout and its Full access tint in both appearances and at narrow widths.
  - Run `model-menu-frame`, because the composer row now wraps earlier.
- **Dead code:** `CheckOutcome.checked`.

**T14 notes** (`spec035/ext-previews`):

- **Manifest.** A viewer that makes requests lists the methods it may ask while it draws one side of a change:
  `preview_methods = ["analyze"]` in `[[contributes.viewers]]` (a one-line array of at most 16 distinct methods; needs
  `requests = true`). The core cannot tell which methods of a program only read, so the extension declares them and the
  core answers nothing else (deny by default). A viewer with requests and no list has no Preview.
  The SDK packager (`sdk/plugins/package.mjs`) parses one-line string arrays for this key. Installed copies of the two
  add-ons must be packaged and installed again to get Preview.
- **Core.** `plugins/review_preview.rs`: `Workbench::review_viewers(proposal_id)` lists the proposal's files an active
  viewer can draw; `Workbench::plugin_review_request(proposal_id, plugin_id, path, side, method, params)` reads that
  side's retained object by digest and runs the program once with it as `document` (the same bounds and run folder as
  `plugin_request`). Host commands `review_viewers` (interactive lane) and `plugin_review_request` (external lane).
- **Interface.** `PluginViewerFrame` gains `review` (proposal and side); `FullReviewDialog` shows **Preview** for such
  files with `ExtensionPreview` (before and after side by side). **Changes** stays the first view. No automatic fall back
  on a viewer error: the viewer shows its own error, and the text views are one click away; a file with no viewer or
  without a previewable side has no Preview.

**T6 notes** (`spec035/core-tools`; core suite, desktop `design_capture`/`app_windows`/`bindings`, typecheck and vitest ran; no
app build, no e2e):

- **Server.** `agent/tools.rs` (+ `tools/http.rs`): one loopback listener per workbench, bound on first use; `POST /mcp`
  only, one JSON-RPC message answered as JSON (202 for notifications), Origin absent or loopback, bearer token per agent
  context, kept for the workbench's life so Claude Code's launch arguments and the session boundary stay the same.
  `initialize` (2025-11-25, 2025-06-18, 2025-03-26), `ping`, `tools/list`, `tools/call`; anything else -32601 (Claude
  asks `server/discover` first). A call acts for the context's single live turn (`TurnHold` around the runner).
  Offered to every specification turn (also compaction), first in each provider's MCP list: Claude `--mcp-config` type
  `http` + allow `mcp__peerspec__*`; Codex `-c mcp_servers.peerspec={url,http_headers,default_tools_approval_mode="approve"}`
  (also when MCP servers are off); ACP `mcpServers` type `http` + `peerspec_*: allow`. Boundaries record the name only
  (`mcp_servers`), so an existing context's first turn after the upgrade restarts once with replay. The OpenCode server
  (OpenCode 2) gets no built-in server: it was not probed.
- **Look.** `design/look.rs`: argument checks (design of the run's working folder, 200–2576 px), the size defaults to the
  request's viewport, else 1280 at 16:10; `LookRequested` notice, `Workbench::pending_looks`/`answer_look`, 30 s deadline,
  the turn's cancellation and close end it. The host (`design_capture/look.rs`, the former look-again window) renders the
  `AgentCopy` view and answers. Pictures go to the object store and `agent_looks` (schema 48, with the `design_checks`
  drop), are served like attachments and joined to the provider's `ViewedImage` step by the screen it named (no
  fallback to another look's picture).
- **Interface.** `ViewedImage` rows read "Viewed an image"; a settled row has a 120 x 90 thumbnail (`li.work-look`), which
  the renderer makes a button posting `openAttachment` with the message id; `DiscussionThread` opens it in
  `AttachmentPreview` among the turn's other looks. Running rows have no thumbnail (the live work update carries no
  references).
- **Fake provider.** `fake-codex` has an `mcp_call` step that reads the server's url and token from its spawn overrides,
  so `design-look` drives the whole chain with the real capture window.
- **For T8:**
  - Run `design-look` (new) and the design scenarios whose rows lost "look again" (`design-result`, `design-variations`,
    `design-actions`), and `web-steps` (Claude turns now carry `--mcp-config`).
  - A real-provider turn in the app was not run: the probes covered the server against each CLI, not the app's own
    launch. Worth one short Claude Code and one Codex turn asking it to look at a design.
  - `cargo check -p peer-spec-ffi`: there is no such crate in this checkout.
  - Collaboration: `WireDesignRequest` lost `look_again` and the wire types deny unknown fields, so a peer on an older
    build refuses design requests from a newer one (and the reverse).
  - The bearer token is visible in the provider's process arguments (Claude `--mcp-config` JSON, Codex `-c`) to processes
    of the same user.
