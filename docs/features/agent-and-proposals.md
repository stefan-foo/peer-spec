# Agent and proposals

Codex integration, prompts, skills, refinement, diagram repair and proposal review/acceptance.

## Provider model discovery

Provider model discovery begins at app startup, while agent turns still require Ask agent or Request edit.

## Codex executable discovery

Codex executable discovery runs without a shell, in a fixed order: the saved path, `$CODEX_INSTALL_DIR/codex`, the official installer locations, the app process’s `PATH`, package-manager locations, then the npm package layout.

- **macOS:** the official locations are `~/.local/bin/codex`, the Codex app bundle and then the ChatGPT app bundle. Both bundles support the current `Contents/Resources/codex-cli/bin/codex` entrypoint and the legacy `Contents/Resources/codex` location. The package-manager locations are `/opt/homebrew/bin/codex` and `/usr/local/bin/codex`. Candidates must be absolute executable files.
- **Windows:** the official location is the Codex desktop app’s package (`app\resources\codex.exe`), newest installed version first. Only `codex.exe` counts on `PATH`. For an npm install (`%APPDATA%\npm` or `NPM_CONFIG_PREFIX`), the native `codex.exe` is found through the `@openai/codex` package’s own metadata. The `codex.cmd`, `codex.bat`, `codex.ps1` and extensionless npm launchers are never run or read, and a saved path naming one is refused. A candidate must be a native executable for the computer’s architecture.

Saved paths take precedence. A missing saved app-bundle binary first follows the relocated entrypoint in the same app; a saved path inside a Codex desktop app package that an update replaced is searched again. Other custom paths remain authoritative, including when unavailable. Discovery updates the setup selection; the normal configure action persists it.

When the selected Codex cannot load your Codex configuration (for example a `config.toml` written by a newer Codex), discovery and agent turns are refused with guidance to update Codex or choose a newer executable; a newer installation further down the order is not used automatically. Focused validation: `./scripts/test-core.sh -p peer-spec-core agent::executable` (macOS) or `cargo test -p peer-spec-core --lib -- agent::executable platform::windows::programs` (Windows).

## Agent file access

Codex agents can read any local file accessible to your macOS account, including other checkouts and uncommitted files, without manual context selection. macOS permissions still apply; only managed agent scratch is writable through provider tools. Runs start from the specification directory and use Codex's normal AGENTS.md discovery. Ask and Request edit keep repository files read-only; exact specification captures still protect reviewed proposal acceptance. Codex continuity persists across Ask actions and provider processes. After upgrading from repository-only reads, use the discussion menu’s Start new agent context once for each existing discussion. The discussion menu also offers Start new agent context when an explicit replacement is needed; unavailable or incompatible threads never fall back automatically. The instruction toggle remains removed.

## Prompt templates

Peer Spec → Settings → Prompts → **Edit comment prompts…** edits Ask, Request edit and Steer templates without requiring Codex discovery. Templates are stored in `~/.peerspec/prompts.json` (or the selected data directory), with a sample preview and Restore All Defaults. Include `{{comment}}` exactly once; `{{repository_path}}` and `{{specification_path}}` are optional. Unknown/incomplete variables are rejected, and inserted comment text is never interpreted as another template. Saving affects subsequently admitted actions; an admitted action or queued steering request retains its wording. Configuration stays in the file; immutable run evidence may retain the rendered input.

## Structured context

The user input contains the rendered template and selected comment once. Required action rules, unseen discussion background and inline source evidence use Codex's separate `additionalContext` field; proposal captures remain the exact reviewed base. The installed provider must advertise this context contract before a turn starts. Permissions, runtime paths and output schema remain structured settings. This uses an experimental Codex protocol field; unsupported providers fail visibly instead of silently dropping grounding.

## Agent questions

Blocking and asynchronous agent questions appear as native option dialogs with descriptions and optional free text. Multiple requests can remain visible; an asynchronous question does not pause the agent. RPC questions retain drafts after expiry. Question forms disappear after successful submission, provider resolution/timeout, or any terminal run state, including asynchronous questions. Retained answer drafts remain stored. Live async answers use confirmed turn steering. Compatible Codex updates are checked by protocol discovery and disposable permission tests, replacing the exact alpha-build hash gate. Schema 1 and 2 state upgrade transactionally to schema 3, preserving discussions and runs.

## Question navigation

Agent question requests show one question at a time with Previous/Next arrows and a position count. Selecting an option or pressing Return in a nonempty custom answer advances; Previous retains answers for editing. Send answers (or Post answers) remains explicit. Opening an inline comment scrolls only as needed to reveal the measured card beneath its source, including large diagrams.

## Review unresolved comments

In a global discussion, choose **Agent** and ask “Look at all my unresolved comments and notes and refine the spec.” Codex receives lookup instructions and can read a fresh snapshot of that specification’s unresolved posted discussions, including historical inline anchors. Other discussion bodies are not injected into every prompt. Resolved/deleted discussions and unposted drafts are excluded; later replies/corrections belong to the next request. Agent proposes changes across existing supported files for **Accept**; Ask only answers. Accept does not resolve discussions. The lookup is bounded to 100 discussions, 2,000 messages and 8 MiB; exceeding a limit reports an unavailable lookup rather than a partial review. See [on-demand comment review validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/on-demand-review-comments.md).

## Skill selection

Type **`$`** in any discussion composer to choose a Codex skill. Opening the composer prepares skills quietly, and closing the picker retains its catalog; no loading message is shown. A suggestion overlay floats outside the comment card, above the composer or below it when space requires, without changing the chat layout, filters as you type, lists project skills first with the project name, and labels personal origins. Arrow keys navigate, Enter/Tab selects, and Escape dismisses the menu. Compact selected names retain exact paths through draft saves, copy/paste and submission, including same-name skills. Ask and Agent activate selected skills through Codex's structured input; Comment only saves them. Changed, missing, disabled or inaccessible packages produce a diagnostic without substituting another skill. Discovery uses the installed provider's own catalog and starts no model turn. See [explicit skill activation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/explicit-skill-activation.md) for validation and provider-loading limits.

## Draft refinement

Discussion composers include a small native **Refine** button for rewriting an unsent draft in place. Settings → Prompt refiner configures global instructions, the same `$` skill picker, and an independent model/reasoning choice. Personal skills are available even without an open specification. Use `{{comment}}` to place the draft in the prompt, or omit it to append the draft once; duplicate placeholders are rejected. Refinement runs in a separate background turn, preserves the draft on errors or cancellation, and cancels if you type or send. Undo refinement remains available until the draft changes. Review and send the replacement yourself. Configuration is stored in `prompt-refinement.json` in the app data directory; no conversation or database migration is required.

In the desktop app the composer's **Refine** works the same way (a spinner and a cancel while it runs, **Undo refinement** until you edit) through the core's `refine_prompt` operation; the desktop Settings do not configure it yet, so it uses what the native app saved. The composer also sends through the core's idempotent `submit_and_act` with a submission identity and, after an uncertain outcome, reads `submission_receipt` before sending again; whether Send is available comes from `composer_state`. See [Discussions in the desktop app](discussions.md#discussions-in-the-desktop-app).

## Diagram repair

Hovering or keyboard-focusing a failed Mermaid diagram in a specification document reveals a Fix diagram control in the upper-right corner. Configure its independent model and reasoning in Settings → Diagram repair. Clicking sends the rendering error and verified diagram location to Codex in an inline Agent discussion; any proposed source correction still requires review and acceptance. If no repair model is set, an alert asks you to choose one in Settings. A model that is set but unusable (no longer offered, or without the chosen reasoning effort) is not checked in advance: the request goes through the same admission as any other send, is refused with the reason shown in the diagram discussion, and keeps the discussion open.

Run `./scripts/test-core.sh -p peer-spec-core composer` for the core's send rules.

## Auto-approve agent changes

Settings → **Agent edits** → **Auto-approve agent changes** saves approval for future Agent/Request edit turns. Enabled requests apply completed edits to existing specification files without an Accept step, retain source history, and refresh the reader. Ask remains read-only. The choice survives restart and other settings saves; changed target files stop automatic application with a visible error unless the request separately opted into conservative merging or bounded reconciliation. Explicit review remains the default. In each session’s composer, the **Agent edit approval** menu beside the model selector offers **Review changes** and **Auto-approve changes**, with the effective app setting selected until you choose a session override. Refine sits on the left of the composer; approval, model and reasoning sit on the right beside Agent/Ask/Comment. Explicit session choices are autosaved, survive restart and override later app-settings changes; each already-started request retains its captured approval. Run `scripts/test-native-proposals.sh --agent-edits-only` for the app-setting checks and `scripts/test-native-conversations.sh --composer-preferences-only` for session persistence.

## Proposal staging and cleanup

Proposal acceptance stages files inside each specification's `.peer-spec/<operation ID>/` directory. After the source result commits, verified redundant copies and the empty operation directory are removed automatically; interrupted cleanup retries on restart or source recovery. Source history stays in the app's object store. Changed files, unknown contents and unresolved recovery are retained with diagnostics. `.peer-spec` is excluded from document discovery and source captures. Existing adjacent `.peer-spec-apply-…` files are left for manual removal; this change does not migrate or clean them.

## Proposal production

Agent proposals can contain compact exact replacements or a digest-pinned file produced by commands in the run's scratch directory. Agents can inspect relevant lines, patch a captured copy and return its path/hash without echoing the entire file. Peer Spec materializes the result for its existing diff and Accept workflow. Canonical files remain unchanged until acceptance. Schema 5 adds durable activity and cached filesystem dates, transactionally upgrading schemas 1–4; older builds cannot open upgraded state. See [workflow refinements and efficiency analysis](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/todo-workflow-refinements.md) for contracts, limits, UX review and validation.

## Proposal diff limits

Proposal diffs support documents up to the existing 2 MiB UTF-8 size limit, including files over 2,000 lines, in inline suggestions and full review. Matching has a 250 ms budget; difficult comparisons may show broader replacement blocks while retaining every source byte. Exact Before/After views remain available.

## Changed targets during review

Suggestions validate only their affected documents. Changes to other files do not warn or block acceptance. When an affected file changes, review recalculates non-conflicting line edits against its current bytes and shows a warning with the updated diff. Accept binds that exact preview; another target change requires refreshed review. Overlapping or ambiguous passages remain blocked. Original proposal evidence and journalled application bytes remain separate for recovery.

## Suggestion history

Suggestions appear after the message that proposed them. Posting another message rejects outstanding suggestions in that discussion and collapses them into expandable history; accepted suggestions also collapse. History keeps the original location and never regains Accept/Reject controls. Drafting alone does not reject suggestions. See [concurrent proposal review](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/concurrent-proposal-review.md) for validation and matching limits.

## Automatic proposal refresh and block review

Completed proposing runs automatically refresh inline diffs and review controls, including unopened conversations. Accept beside a changed block applies only that block; Accept all applies all remaining changes in that proposal across its files. Reject preserves already accepted blocks, and Resolve changes only discussion status. These actions share current previews across chat, reader and full review, with visible application errors. Schema 8 transactionally upgrades schema 7 while retaining proposal evidence and every source-operation journal; older builds cannot open the upgraded state. See [automatic proposal and block review validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/automatic-proposal-block-review.md).

## Editing modes and the Activity dropdown

Each specification has its own **Activity** dropdown anchored below the toolbar icon, with the same native arrow as Notifications. Settings → Agent edits offers **Agent mode** for the open specification: **Parallel** (the default), **Sequential**, or **Single worker**; a mode change takes effect immediately when idle, or after existing queued work, active sessions and review finish. The first editing request in a new chat waits during the transition; updates to already queued chats and personal Ask remain available. Activity shows the current mode and any pending switch. Different specifications can work concurrently within the existing four-provider limit. Sequential and Single worker queue each chat once; additional submissions update that waiting work at the same position. Both capture fresh source and the latest bounded originating-chat context at dispatch, including comments and Ask replies. Their composer receipt shows **Queued** and the queue position. **Run now** explicitly runs an independent waiting Sequential request in parallel after a conflict warning; required-result dependencies still wait and the specification stays Sequential. The composer offers Comment / Ask / Agent in Parallel and Sequential. Single worker offers Comment / Ask / Submit work. **Submit work** sends the exact nonempty draft directly to the worker through the primary Send button or Enter; **Refine** remains optional before sending. Ask stays in the personal session. The worker receives the explicitly submitted request and its originating-chat context while keeping its provider context separate from the personal session; unrelated discussions remain excluded. Empty input never resubmits an old worker request. Posting Comment starts no provider.

## Activity history and queue control

The dropdown shows inline retained changes for the selected request alongside submitted instructions, dates/times, original chats, questions, source outcomes and review decisions, with newest submissions first. Queue position remains explicit and independent of chronological history. **Go to chat** opens attached inline discussions at their document passage; unattached discussions remain in the browser. The composer receipt offers **Show activity**, plus **Run now** for eligible queued Sequential work; historical diagnostics belong in the inspector. Waiting requests can be reordered with the selected item’s up/down arrows beside the Requests count, revised or removed; revision retains the original input. Review and partial acceptance hold subsequent requests. Failed/rejected/cancelled work pauses the queue and identifies the request needing attention; **Skip and resume** does not satisfy a declared prerequisite. Restored queues require **Resume**. Admission is limited to 100 unsettled requests and 8 MiB of retained input per specification. Waiting requests consume no provider slots.

## Activity settings and conflict handling

Use the dropdown’s **Activity settings** button for specification overrides, or Settings → **Agent edits** for defaults. Conflict handling is separate from approval: **Review changed targets** retains existing behavior; **Merge independent changes** permits checked line merging; **Merge and reconcile overlap** allows one additional model turn against current source. Automatic application still requires the request’s captured **Auto-approve changes** choice. Contradictory requirements or missing evidence remain visible for a human decision. Fresh/Compact context commands apply to the next explicit worker submission and do not launch work themselves. See [coordination implementation and validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/editing-coordination.md).

## Activity and worker handoff validation

See [Activity and contextual worker handoff validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/activity-worker-handoff.md) for the follow-up checks.

## Activity presentation and inline chat persistence

Activity uses a compact description of the specification's execution mode. Its settings open below the icon in a native popover over retained history. Worker context, model and reasoning controls follow the selected mode and appear only for Single worker, including while an older mode finishes. The inactivity timeout appears only when context reuse is enabled. Requests header arrows move the selected queued request while dated history retains its order. Older runs whose discussions were deleted remain visible with “Time unavailable”; an absent timestamp no longer blocks Activity or Agent send. The inline chat list's pin and explicit expand/collapse choices save immediately in `presentation.json` and survive app launches, alongside appearance and catalog ordering. Opening a specific chat can reveal the list temporarily without changing the saved disclosure choice. The rail's Escape handler closes the selected chat first; otherwise it saves the collapsed choice. Run `scripts/test-native-reader-rail.sh --disclosure-persistence-only` for restart and save-failure checks. Run progress, steering receipts and Activity update from the core's change notices; nothing polls. Activity re-reads a specification's queue when the core announces a change to it, so mounted session lists and composers stay current without per-chat checks, and it re-reads run progress and update receipts only while its dropdown is open or a composer shows that queue. A failed read is shown in place and later notices keep updating it. When a queue's dispatcher stops without recording a pause, Activity shows why until the queue is resumed. Small session-list numbers show queue order and update after reorder, cancel and dispatch. Personal streaming follows each active turn's notices and refreshes Activity on admission, stop and completion. The [performance audit](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/activity-performance-audit.md) records remaining optimization opportunities.

## Blocked queues

If a queued request blocks later work, Activity identifies the blocking status and offers **Show request**. **Skip and resume** marks the listed blockers as skipped and resumes other queued work; requests depending on them remain blocked. Old parallel-session failures remain in history and do not trigger this queue warning. The core decides the blocker: a request that needs attention, needs recovery, or needs resubmission each blocks the queue with its own explanation, and **Skip and resume** is offered only for requests that need attention.

## Agent mode selector and quit warning

There is one **Agent mode** selector for the open specification. Activity uses native play/pause controls, and the toolbar icon has no persistent selected bezel. See [Activity dropdown validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/activity-dropdown.md).

Quit and Restart ask the core what is in flight before they do anything. When Codex turns or editing jobs are running or queued, or a Git operation, a source change, a message being sent, a prompt refinement or an unsaved draft exists, a warning lists each kind of work. **Keep working** changes nothing. **Stop sessions and quit** (or **Quit anyway** when no Codex session is involved) stops the running turns, saves drafts, pauses queues instead of cancelling them, waits a few seconds for the stopped turns to settle, closes the data folder so a relaunch can open it at once, and then quits. Paused queues stay paused after the next launch until you press **Resume** in Activity. Stopping a session returns at once; its final state arrives as a normal run update. Run `scripts/test-native-conversations.sh --quit-lifecycle-only` after building for the warning, cancel, confirm, idle, unreadable-status and close checks.

## Blocked decisions

When a suggestion cannot be decided, its disabled Accept, Accept all, Reject and Refresh controls explain why in their tooltips: it was already accepted or rejected, a source change for it is still being applied, a source change needs recovery first, or no current preview exists (refresh the suggestion). The core decides what the displayed evidence permits and still revalidates every decision, so a stale control is refused rather than applied. Accepted and rejected suggestions are collapsed history; they are opened and read only when you expand them, and the reader places only outstanding suggestions. Run `./scripts/test-core.sh -p peer-spec-core presentation` for the rules and `scripts/test-native-proposals.sh` for the controls after building.

## Sending from the composer

Send posts the draft and acts on it in one core command, so a message is never posted without its action. Retrying a send reuses the same identity, and the core returns the original receipt instead of posting twice. If the outcome of a send is unknown, Peer Spec asks the core whether it recorded the message before offering another send; "nothing was posted" keeps your draft and lets you send again. If the draft changed elsewhere, the current text is sent once under a new identity. The receipt decides what you see:

- **Ask** or **Agent** in Parallel sessions starts a Codex turn.
- **Agent** in Sequential sessions or Single worker shows **Queued · Queue position N**; a later send for the same chat replaces its waiting request at the same position.
- With a running turn selected, the message steers it and the composer shows the delivery state. When that turn has ended, the message is not posted, your draft is kept and the reason is shown; steering never starts another turn.
- While a mode change is pending, a first editing request is refused and the draft is kept; Ask stays available.

A new chat shows the same notices before its first post. The core answers for the unposted chat from its draft, so the **Submit work** label, the queue help ("Queue this chat for the specification's worker") and the pending-mode and provider notices appear as soon as the composer opens, not after the first message. Models discovered in Settings count: when the provider is usable but no model list is known yet, the composer does not hold Send back and the model is checked when you send. Reading the answer never starts Codex.

The model and effort are the chat's own choice; the core adds the Settings defaults and, for Single worker jobs, the specification's worker override when it dispatches the job, so an unavailable worker model fails that job rather than disabling Send. The composer's **Continue conversation** button, which asks Codex about an already posted comment, still sends that comment's own action. Run `./scripts/test-core.sh -p peer-spec-core composer` for the core's rules, including a new chat's answer and Settings-only discovery, and Run `scripts/test-native-conversations.sh --agent-send-only` and `scripts/test-native-proposals.sh --sequential-run-now-only` after building.

## Recovery blockers

If a source change or a specification creation is interrupted and the core cannot settle it by itself, Peer Spec shows a persistent notice instead of failing silently. It never blocks the window.

- **Source change partly applied** appears at the top of the specification's reader with **Complete** (install the remaining files), **Revert** (swap the installed files back to their original content) and **Abandon (keep files)** (release the specification and touch no file, which can leave old and new content mixed). When Peer Spec cannot observe which files were installed, only **Abandon (keep files)** is offered.
- **Specification creation failed** appears in the project's overview, in the Add Specification sheet and as a caution symbol on the project row, with **Discard**, which removes the creation's private staging folder when it holds only the generated README and keeps any other file as found.
- **A Codex run could not be recovered** appears in the discussion's composer and **The editing queue could not be restored** on the specification. Neither offers an action: Peer Spec tries again at the next launch, and the queue stays paused until you resume it in Activity (**Show activity** opens it).

Every action asks for confirmation and explains what it does to the files. A refused action keeps its notice and shows the core's reason. Notices update from the core's recovery and catalog changes and disappear when the core settles the operation. Run `scripts/test-native-proposals.sh` for the wording and action checks and `scripts/test-native-projects.sh` for the project surfaces after building. The interruptions themselves are covered by the core's recovery tests (`./scripts/test-core.sh -p peer-spec-core recovery`); a mounted check of an interrupted operation on screen is not automated.
