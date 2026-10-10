# Agent feature: UI/UX reconstruction reference (native macOS app)

Source of truth: `macOS/PeerSpecApp/Features/Agent/*` (AG/), `App/PeerSpecLifecycle.swift` (LC), `App/InlineNotice.swift` (IN), `Features/Projects/WorkbenchView.swift` (WV), docs `docs/features/agent-and-proposals.md` and `docs/features/settings-and-storage.md`, and screenshots in `.specs/SPEC-001-local-macos-workbench/evidence/screenshots/{activity-dropdown,activity-worker-handoff,composer-refinement,editing-coordination}`.
Screenshots are @2x (divide pixel sizes by 2). Several are earlier iterations (see section 12); where they differ, the code wins.
Line references: `EA:n` = `AG/EditingActivity.swift` line n; other files are named explicitly.

## 1. Surfaces overview

| Surface | Host | Source |
|---|---|---|
| Activity toolbar button | Toolbar icon (list.bullet.rectangle), 32x22, one per open specification | EA:355-365, WV:67-69 |
| Activity panel | Native NSPopover anchored below the toolbar button, transient (closes on outside click) | EA:516-580 |
| Activity settings | Second popover anchored to the sliders button inside the panel | EA:723-768 |
| Composer receipt line | Above the chat composer ("Queued · Queue position N", Run now, Show activity) | EA:369-395 |
| Composer agent controls | Edit-approval menu, model menu, reasoning menu, message mode, send/stop | AG/AgentControls.swift, AG/AgentComposer.swift |
| Run status, steering, questions | Inside composer | AG/AgentComposer.swift:49-140 |
| Settings window sections | Appearance, Inline chat, Capabilities, Prompts, Prompt refiner, Diagram repair, Diagnostics, Agent edits, Storage | AG/ProviderSettingsView.swift |
| Prompt / refiner sheets | Modal sheets from Settings | AG/PromptSettingsView.swift, AG/RefinementSettingsView.swift |
| Notifications bell | Toolbar popover | AG/AgentNotifications.swift |
| Quit/Restart warning, Run-now warning | NSAlert | LC:120-136, EA:254-262 |

Web port note: NSPopover maps to an anchored popover (arrow, transient dismissal) with a fixed content size; do not turn it into a floating window.

## 2. Activity panel

### 2.1 Size and layout
| Item | Value | Ref |
|---|---|---|
| Content size (ideal) | 720 x 520 pt (`presentationSize`) | EA:40, 361 |
| Minimum | 640 x 420 | EA:675 |
| Background | window background colour | EA:676 |
| Structure | VStack(spacing 0): header, optional blocker bar, Divider, then HSplitView (list / detail) or empty state; failure notices at bottom | EA:598-674 |
| Split | left list min 240, ideal 290, max 320; right detail min 300; draggable native divider | EA:649-655 |
| Loading | centered indeterminate spinner while snapshot is nil | EA:659 |
| Bottom notices | Divider + InlineNotice padded 12; warning notice titled "The queue stopped dispatching work" with "...Resume the queue to continue." | EA:661-673 |

No responsive collapse exists: the panel is a fixed-size popover (min 640). "Narrow" screenshots only show the older inline layout in a narrow app window.

### 2.2 Header (EA:683-729)
HStack(alignment top, spacing 16), padding 16. Left column VStack(leading, spacing 6); right cluster HStack(spacing 8), control size regular.

| Element | Spec |
|---|---|
| Title | "Activity", `.headline` (13pt semibold) |
| Mode line | caption, secondary: "Agent sessions run in parallel" / "Agent sessions run in sequence" / "A single worker runs submitted requests" (EA:770-776) |
| Pending-mode line | clock icon + "Next mode: {Mode} · Finishing existing work" (EA:688-691) |
| Reason line | caption secondary, core text such as "Queue paused" / "Queue paused after restart"; hidden in Parallel and when blocker kind is needsAttention (EA:692-695) |
| Context line | Single worker only: "Next worker request: Fresh context" or "Next worker request: Compaction" (EA:696-699) |
| Pause/Resume | borderless icon-only. Paused: play.fill, tooltip "Resume queued work"; running: pause.fill, tooltip "Pause after the current request". Hidden in Parallel. Disabled while saving. id `toggle-editing-queue` (EA:703-712) |
| Worker context menu | Only when selected and effective mode are both Single worker. Menu, icon arrow.triangle.2.circlepath, renders as a bordered pill "refresh icon + chevron-down". Tooltip "Worker context for the next submitted request". Items: "Fresh context for next request", "Compact before next request" (EA:713-722) |
| Settings button | slider.horizontal.3, icon-only, 32x22, rounded bordered, a11y label "Activity settings", id `configure-activity-settings` (EA:723-726) |

Right cluster order: [play/pause] [context menu] [sliders].

### 2.3 Blocked-queue bar (EA:602-619)
Only when the core reports a blocker. HStack(spacing 10), padding horizontal 16, bottom 12.
- Left: icon `exclamationmark.circle` + caption secondary text. Copy (EA:779-800):
  - needsAttention, one request: "A failed request blocks the queue" / "A rejected request blocks the queue" / "A cancelled request blocks the queue" / "A request needs your answer before the queue can continue" / "A request blocks the queue"; several: "N requests block the queue"
  - recoveryRequired: "A request needs recovery before the queue can continue" / "N requests need recovery before the queue can continue"
  - needsResubmission: "A waiting request needs to be resubmitted before the queue can continue" / "N waiting requests need to be resubmitted before the queue can continue"
- Right, small buttons: "Show request" (selects first blocker); "Skip and resume" or "Skip N and resume" only for needsAttention. Tooltip: "Mark these requests as skipped and resume the queue. Requests that depend on them remain blocked." (EA:612-615)

### 2.4 Request list (left pane)
Pane header (EA:626-633): HStack, padding h14 v10: "Requests" `.subheadline` semibold; Spacer; queue arrows; count (caption, secondary, id `editing-request-count`). Divider below.

Queue arrows (EA:840-871): two borderless small icon buttons `arrow.up` / `arrow.down`, spacing 4. A11y labels "Move earlier in queue" / "Move later in queue". Tooltips "Move the selected queued request earlier without crossing its required result" / "Move the selected queued request later without crossing a request that requires its result". Always rendered, disabled (dimmed) unless the selected row has a queue position and the core says `canMoveEarlier`/`canMoveLater`.

List: macOS inset list, single selection. Sort: newest submission first (`submissionOrder` desc) (EA:635). Selected row: translucent grey rounded fill (~8pt radius, inset from pane edges); thin separators between rows (see blocked-queue screenshot).

Row (EA:810-836), VStack(leading, spacing 7), vertical padding 7:
| Line | Spec |
|---|---|
| 1 | [mini spinner if run active] status label `.caption` semibold (secondary; **orange** if `needsAttention`, e.g. Rejected); Spacer; "Queue position N" `.caption2` secondary when waiting |
| 2 | instruction, `.body`, max 2 lines |
| 3 | timestamp `.caption2` secondary, locale medium date + long time (e.g. "4. 10. 2026. at 22:58:29 GMT+2"), or "Time unavailable" |

Drag and drop: rows with a queue position are draggable (payload job id) and are drop targets; drop inserts the dragged job before the target. Only when effective mode is not Parallel (EA:636-643).
Context menu: "Remove request" (queued), "Stop this job" (run active) (EA:830-835). A11y id `activity-job-{id}`.

Status labels (EA:10-20): Queued, Running, Waiting for review, Applied, Already satisfied, No changes, Failed, Cancelled, Rejected, Recovery required, Needs resubmission, Skipped, Needs clarification. Modes: Parallel, Sequential, Single worker.

### 2.5 Detail pane (EA:874-950)
ScrollView, VStack(leading, spacing 14), padding 16. Top to bottom:

| Block | Spec |
|---|---|
| Header row | state label `.title3` semibold; Spacer; **"Go to chat"** small bordered button (id `activity-go-to-chat`); closes the panel and navigates to chat/passage |
| Timestamp | caption secondary |
| Metadata | "{Mode} · {requestedModel} · {requestedReasoningEffort}" caption secondary, e.g. "Single worker · fixture · high" |
| Divider | |
| "Submitted instruction" | subheadline semibold; instruction text, selectable |
| Divider | |
| Prerequisite | caption: "Requires saved result from {first 8 chars of job id}" |
| Diagnostic | InlineNotice from `diagnostic ?? run.error`; severity: Skipped = information, needsClarification/needsResubmission = warning, else error |
| Provisional text | live partial agent output, selectable |
| Changes | If a proposal exists: "Changes" subheadline; proposal status caption ("Pending", "Rejected"); source notice; per file: doc.text icon + relative path (caption, selectable), then diff blocks (height clamp 56..180 = rows*18+24; line-number gutter; red removed / green added rows; monospaced 12 on dark code panel). If no blocks but sources differ: DisclosureGroups "Before" / "After" (180pt). Empty: "No retained file changes". Loading: small spinner. Then **"Full review"** button |
| Agent questions | question cards (section 5) |
| Edit | For states Queued, Needs resubmission, Failed, Cancelled, Rejected, Recovery required, Needs clarification: button **"Edit queued request"** (Queued) or **"Revise and resubmit"**. Expands: TextEditor (min 100, a11y "Queued instruction"), Picker "Requires saved result" ("No prerequisite" + earlier non-skipped jobs, label = first 50 chars of instruction), caption "Resubmit using {mode}", buttons "Save revised request" (disabled if blank or saving) and "Cancel" |
| Live update | When run is running: TextEditor (min 60; a11y "Worker update"/"Agent update") + "Send update to worker" (Single worker) or "Send update to agent"; disabled when blank/saving/uncertain/pending |
| Delivery check | "Check update delivery" when outcome uncertain; caption "Update: {status}" + detail. Status labels: Queued, Sending, "Delivered to Codex", Rejected, "Delivery uncertain — check before another action" (AG/AgentComposer.swift:238-247) |
| Worker history | Single worker: DisclosureGroup "Worker context history" with caption lines |
| Action row | HStack of default bordered buttons: **"Run now"** (Queued + Sequential only; disabled unless core `canRunNow`; tooltip "Run this queued request alongside other sessions", or with a prerequisite "Requests with a required result must stay in the queue"; id `activity-run-now`), **"Stop this job"** (run active), **"Remove"** (has queue position) |

"Move up"/"Move down" text buttons and "Open originating chat" appear only in older screenshots; the current code uses the header arrow icons and "Go to chat".

### 2.6 Empty states (EA:621-655, 802-808)
VStack centered, spacing 10, padding 24: icon list.bullet.rectangle 28pt tertiary; title `.headline`; detail `.callout` secondary centered.
- No jobs: "No activity yet" / "Agent requests for this specification will appear here."
- No selection: "Select a request" / "Inspect its instruction, progress and outcome."
- Opened without an anchor: failure notice "Open this specification to view its activity."

### 2.7 Composer receipt (EA:369-395)
Right-aligned HStack above the composer, caption secondary: "Queued · Queue position N" (id `editing-receipt-queue-position`); borderless caption buttons "Run now" (queued + Sequential) and "Show activity". Shown for the chat's newest non-skipped job. Position capsule `QueuedSessionBadge` for session rows: caption2 monospaced-digit medium, secondary text, secondary 14% fill, min 18x18, padding h5, tooltip "Queued, position N" (AG/QueuedSessionBadge.swift).

## 3. Activity settings popover (EA:731-768, AG/SettingsPicker.swift, AG/InfoHelp.swift)

| Item | Spec |
|---|---|
| Container | popover, VStack(leading, spacing 16), padding 18, **width 560**; height fits content (about 198 pt Parallel to 332 pt Single worker in screenshots) |
| Title row | "Activity settings" `.headline`; Spacer; xmark icon-only plain button, label/tooltip "Close settings" |
| Sub-header | caption secondary "Using app default" or "Settings for this specification", plus borderless caption "Use app default" at right (only when overriding; saves nil, resets draft, closes) |
| Row (SettingsPicker) | HStack(center, spacing 10), min height 26: label flexible left (wraps); **pop-up menu fixed width 250** (menu style, regular, up/down double chevron); 20x20 help column (info button, or empty spacer so menus stay aligned) |
| Footer | Divider; HStack: small spinner when saving, Spacer, "Cancel" (reverts draft, closes), **"Save"** (prominent accent, id `save-worker-settings`); disabled while saving |
| Semantics | edits are a local draft until Save; Cancel discards |

Rows (EA:1001-1061):
| Row | Options | Shown when | Info popover text |
|---|---|---|---|
| Conflict handling | Review changed targets / Merge independent changes / Merge and reconcile overlap | always | "Applies to future requests. Clean merging preserves unambiguous independent line changes. Reconciliation permits one additional model turn for overlap and requires a compatibility decision. Automatic source application still requires each request's separate Auto-approve selection. A clean text merge does not prove that requirements agree." |
| (Divider) | | Single worker, popover only | |
| Worker context | Automatic reuse / Fresh for each job | selected mode = Single worker | "Compatible worker jobs may reuse a specification-owned provider session with fresh source and verified receipts. Chat history stays separate. Fresh context retains source history and job attribution. Queued requests keep their submitted choices." |
| Fresh context after inactivity | Disabled / 10 minutes / 1 hour / custom "N minutes" | Single worker and context = Automatic reuse | none |
| Worker model | Use app default / provider models / "Unavailable: {id}" for a saved model no longer offered | Single worker | none |
| Worker reasoning | capitalized efforts of the model | Single worker and model chosen; changing model resets to that model's default effort | none |

Info button (AG/InfoHelp.swift): `info.circle`, secondary, padding 2, plain; opens on hover and on click; popover with arrow at bottom edge, callout text, selectable, width 280, padding 12; stays open while pointer is inside. A11y label = help title, hint = details.

Parallel mode shows only Conflict handling.

## 4. Composer agent controls (AG/AgentControls.swift, AG/AgentComposer.swift)

Bottom row (control size small; ViewThatFits: one row, else two rows right-aligned, spacing 8/6):
`[Refine][undo]  <spacer>  [approval] [model] [reasoning] [message mode] [send/stop]`

| Control | Spec |
|---|---|
| Refine | bordered small "Refine" (tooltip "Refine this draft using your global instructions and model"); while running: mini spinner + xmark button "Cancel prompt refinement"; afterwards arrow.uturn.backward "Undo refinement" (AG/DraftRefinement.swift:339-366) |
| Agent edit approval | Only in Propose-changes mode. Icon-only menu: `hand.raised` (Review changes) or `checkmark.circle` (Auto-approve changes); inline radio items "Review changes" / "Auto-approve changes"; tooltip "Agent edit approval for this session: ..." |
| Model | Before models are loaded: button with `cpu` + "Choose model" / "Loading models…" (tooltip "Load available Codex models"). After: menu showing display name (1 line, middle truncation), radio list of models, Divider, "Refresh models" (arrow.clockwise). Tooltip "Choose a model for this message" |
| Reasoning | menu showing capitalized effort (or "Reasoning"); only when a model is selected; tooltip "Choose reasoning effort" |
| Message mode | menu showing mode label (Comment / Ask / Agent / worker submit label); high layout priority |
| Send / Stop | prominent (accent) icon-only: `arrow.up` send; `play.fill` for "Continue conversation"; `stop.fill` "Stop Codex" while a run is active. Tooltip "{send help} (Enter); Shift–Enter adds a line" or "Stop the active Codex turn". ids `post-comment`, `stop-codex` |

Model/reasoning menus are disabled while models load, configure, or a run is active.
Pending action: notice "Agent action pending" (or the error), borderless "Retry agent action" (arrow.clockwise; "Retry the retained agent action without posting another comment") and "Retire agent action" (xmark; "Discard this retained action and capture a newer one explicitly").
Refinement chip: borderless caption "Refining suggestion" (arrow.triangle.branch) + xmark "Cancel refinement".
When sending is unavailable: information notice with the reason, plus borderless "Show activity" if a mode change is pending.

## 5. Run status, steering, questions

| Element | Spec | Ref |
|---|---|---|
| Run status | Only while active: small spinner + caption label; tooltip "{model} · {effort}". Labels: Preparing Codex, Codex is working, Waiting for your answer, Applying changes; terminal: Completed, Stopped, Failed, Interrupted, Queued | AG/AgentComposer.swift:3-24, 49-56 |
| Provisional response | scroll area max height 150, selectable, a11y "Codex provisional response", hidden when Completed | :57-61 |
| Errors | InlineNotice (error) | :62 |
| No changes | `text.badge.xmark` + caption secondary "No changes were suggested" | :63-68 |
| Steering | caption "Steering comment #N: {first 90 chars}" (2 lines), "Steering: {status}" + detail; button "Check steering delivery" (tooltip "Check the same request; never resend uncertain input") | :112-129 |
| Stop | `stop.fill` replaces send; "Stop this job" in Activity | |

Question form (AG/AgentQuestionForm.swift): card, padding 10, radius 8, fill quaternary 50%. Title label with `questionmark.bubble`, subheadline medium: "Answer to continue" (blocking), "Answer when ready · agent is continuing" (async), "Answer requested", "Retained question" (not live). Nav row (small): "Previous" (arrow.left), centred caption "Question N of M", "Next" (arrow.right). Content: optional header (caption semibold secondary), question text, option rows as plain buttons with radio icon (`circle` / `largecircle.fill.circle`), bold label + caption description, padding 6; free-text field "Your answer" / "Other answer" when `isOther` or no options. Choosing an option or Return advances. Footer: delivery caption, "Retry save" icon (arrow.clockwise) on failure, stop icon button, prominent "Send answers" / "Post answers" (arrow.up; tooltips "Send these saved answers to the current question" / "Post these answers as a comment. This does not start the agent."). Height fits content; scrolls (max 320) when too tall.

## 6. Dialogs and warnings

| Dialog | Title | Body | Buttons | Ref |
|---|---|---|---|---|
| Run now (sheet on window, warning style) | "Run this request now?" | "Runs alongside other sessions. Their changes may conflict." | **Cancel** (default, Return) then "Run now" | EA:254-262; `sequential-run-now-warning.png` (260x218 pt) |
| Quit/Restart, agents active | "Agent sessions are still working." | "Quitting stops the active sessions. Your discussions and saved work will remain available." ("Restarting stops..." on restart) + bullet lines | "Keep working" / "Stop sessions and quit" (or "...and restart") | LC:120-136; `quit-active-warning.png` |
| Quit, other work only | "Peer Spec is still working." | "Quitting interrupts the work below. Your discussions and saved work will remain available." | "Keep working" / "Quit anyway" ("Restart anyway") | LC:127-134 |
| Draft save failure | "Some draft text could not be saved." | "Keep Peer Spec open to retry saving. Quitting now discards unsaved changes." (restart: "Keep Peer Spec open to retry saving before restarting.") | "Keep working" / "Quit without saving" (not on restart) | LC:197-202 |
| Stop failed | "Codex has not stopped" | error text | | LC:190 |
| Clear temporary files | "Clear temporary files?" | "Remove finished-run working copies, scratch files and debug logs. Those files cannot be recovered. Specifications, discussions, answers, drafts, proposals and saved source history stay available. Active work is skipped." | Cancel / "Clear temporary files" (destructive) | AG/StorageSettingsView.swift:165-172 |

Quit bullet lines (LC:6-60, "1 x" / "n xs"): "{n} Codex turn(s) will be stopped." / "{n} running editing request(s) will be stopped." / "{n} queued editing request(s) will be paused, not cancelled, until you resume them." / "{n} Git operation(s) will be interrupted." / "{n} source change(s) being applied will be interrupted and need recovery." / "{n} message(s) still being sent will be interrupted." / "A prompt refinement will be cancelled." / "{n} background operation(s) will be cancelled." / "{n} draft(s) held only in memory will be saved if they contain text."
Behaviour: Keep working changes nothing; confirming stops turns, saves drafts, pauses (never cancels) queues, waits a few seconds for stop, closes the data folder, then quits. The screenshot shows two stacked full-width buttons under a centred icon, title and text.

## 7. Settings window (AG/ProviderSettingsView.swift:36-170)

Fixed **720 x 480**. Left sidebar 175 wide (padding 12, fill secondary 5%, items spacing 4) + Divider + scrolling content (padding 24, VStack spacing 18). Section title `.title3` semibold. Sidebar item: Label(icon+name), padding h10 v9, selected = accent 14% fill, radius 7, "selected" trait.
Footer (only Inline chat, Diagram repair, Agent edits): Divider, right-aligned: spinner + "Saving…", or `checkmark.circle.fill` "Settings saved" (secondary), prominent "Save" (Return, disabled unless draft valid), padding 16. Other sections autosave on change.

| Section | SF Symbol | Content |
|---|---|---|
| Appearance | paintpalette | appearance preference (autosave) |
| Inline chat | bubble.left.and.bubble.right | "Choose the default model and reasoning for new discussions."; "Discussion tabs" headline + (i) "When several discussions share a document block, keep their tabs on one row with arrow buttons, or wrap them into rows. This choice is saved immediately."; segmented "When tabs overflow"; Divider; "Default model", "Default reasoning" pickers (reasoning disabled when none); fallback "Load available Codex models to choose a default."; "Refresh models"/"Loading models…" button; caption "Each discussion retains its own model, reasoning and Comment/Ask/Agent mode. Changes made in a chat do not overwrite these defaults." |
| Capabilities | puzzlepiece.extension | toggle rows (switch at right; left 20pt icon, title, caption description), separated by Dividers: "MCP servers" (server.rack) "Use servers configured directly in Codex."; "Plugins" (puzzlepiece.extension) "Use installed plugins and their capabilities."; "Skills" (wand.and.stars) "Include the Codex skills catalog for this session."; footer caption "Toggles save immediately and apply to new agent contexts. Running contexts keep their existing capabilities." |
| Prompts | text.alignleft | "Customize the instructions sent with comments for discussion, proposed changes, and steering."; button "Edit comment prompts…"; caption "Preview templates and their variables before saving. Prompts are stored in a local configuration file and can be edited while Codex is offline." |
| Prompt refiner | wand.and.stars | button "Configure prompt refiner…" + (i) "Set the prompt, skills, model and reasoning for Refine in every discussion. Refinement runs in the background and replaces the unsent draft. Review before sending, or use Undo refinement." |
| Diagram repair | wrench.and.screwdriver | headline "Fix failed Mermaid diagrams" + (i) "The Fix diagram button creates a diagram discussion and asks Codex to propose a correction for review. It includes the rendering error and uses this model and reasoning choice. The source changes only after you accept a proposal."; pickers "Model" (placeholder "Choose a model", "{id} (saved)") and "Reasoning" ("Choose reasoning", "{Effort} (saved)"); "Refresh models" |
| **Diagnostics** | ladybug | one toggle row "Debug diagnostics": "Save startup logs and prompt copies for new runs. Off by default; existing diagnostic files are retained." (autosave; id `debug-diagnostics`) |
| Agent edits | pencil.and.outline | With a spec open: "Agent mode" picker (Parallel / Sequential / Single worker) + (i) "Applies to the open specification. Parallel lets sessions run independently; Sequential orders their edits; Single worker receives drafts explicitly sent with Submit work. Existing work keeps its submitted choices."; caption "Current: {mode}. Existing work will finish before switching." when pending; Divider; options form (app-default variant: no "Using app default" header); Divider; "Auto-approve agent changes" switch + (i) "Agent requests apply completed edits to existing specification files without an Accept step. This toggle saves immediately as the default for new requests. Each session can choose its own approval beside the model selector. Ask stays read-only. Changed target files require review unless the request separately opted into clean merging or bounded reconciliation; source history and recovery evidence are retained." Without a spec: caption "Select a specification to choose its agent mode." then the form. (Older light screenshot `actual-agent-settings-light.png` shows "Default editing mode"/"Parallel sessions" labels and no footer.) |
| Storage | internaldrive | headline "Local storage" + (i) cleanup help; total size `.title2` monospaced digits, right "{x} available to clear"; grid Category / Size / Available to clear (Agent run files, Provider temporary files, Saved source and images, Discussions and history, Git worktrees, Settings and other files; "Retained" when nothing removable); captions for protected runs and busy temp files; Divider; "Refresh", spinner + "Cancel" while working, "Clear temporary files…"; caption "Specifications, discussions and saved history are kept."; completion label with `checkmark.circle` |

Sheets: Comment prompts (620 wide, padding 24; title `.title2` bold + (i) "Customize the wording sent with a selected comment. Include {{comment}} exactly once. Optional variables are {{repository_path}} and {{specification_path}}. Unknown or incomplete variables are rejected. Permissions, supporting context and response rules remain application-owned."; segmented "Action": Ask / Request edit / Steer; monospaced editor height 170 with separator border; "Restore all defaults" (left) and "Preview sample" (right); preview box 110 high, monospaced caption; caption "Configuration: {path}"; footer Cancel (Esc) / Retry loading / spinner / Save (Return, prominent)). Prompt refiner (580 wide: "Prompt" headline + (i) "Type $ to select skills. Use {{comment}} to place the draft, or leave it out to append the draft once at the end. Project skills must be available in the discussion being refined. These settings apply to every discussion.", skill-aware editor, Model and Reasoning pickers, "Refresh models", Cancel / Save; Save disabled until model and effort chosen).

## 8. Provider / model choice
- Only Codex is present in the Swift UI (labels "Codex", "Stop Codex", "Load available Codex models").
- Discovery runs at app start and on explicit "Refresh models" (model menu and Settings).
- Per-chat model and reasoning autosave and never overwrite the defaults (Settings > Inline chat). Reasoning options depend on the model; changing the model resets reasoning to that model's default.
- Missing saved choices are shown explicitly ("{id} (saved)", "Unavailable: {id}") rather than silently replaced.
- Single worker has its own model/reasoning override in Activity settings; "Use app default" inherits.

## 9. Notifications bell (AG/AgentNotifications.swift)
Toolbar `bell` / `bell.badge.fill` plus unread count (caption bold, monospaced digits). Popover 360x360, padding 16: "Notifications" headline, "Clear All" (disabled when empty). Empty: bell icon, "No Notifications", "Completed agent answers and suggestions appear here." Rows: accent `circle.fill` dot, bold detail (callout), title (callout, 2 lines), `chevron.right` secondary, padding 10, plain button. A11y "Notifications, N unread".

## 10. Colours, type, separators

| Token | Value |
|---|---|
| Fonts | SF system. headline 13 semibold; title3 15 semibold; title2 about 17-22; subheadline 11 semibold; body 13; callout 12; caption 10; caption2 about 10 (lighter use). In web: system-ui 13px base with 11/10px captions |
| Text | primary; secondary for captions/metadata; tertiary for empty-state icon |
| Needs-attention label | system orange |
| Backgrounds | window background (dark about #323232, light about #ececec). List pane is darker than detail in dark mode (about #1e1e1e vs #323232), white vs light grey in light |
| Selected row | translucent grey (dark about #484848), radius about 8 |
| InlineNotice (IN:5-65) | callout, padding 10, radius 6, fill primary 3.5%, 1px border accent at 24% (65% in increased contrast). Accent error dark rgb(224,145,140) / light rgb(158,64,61); warning dark rgb(217,176,110) / light rgb(135,94,41); info secondary. Icons exclamationmark.circle.fill / exclamationmark.triangle.fill / info.circle.fill; optional semibold title |
| Diff | removed rows red tint + red text, added green; monospaced 12 on dark panel; line-number gutters |
| Separators | native 1px dividers: header/body, list header/list, split divider (darker in dark mode) |
| Accent | system blue (prominent buttons, selected sidebar item 14%) |
| Capsule badge | secondary 14% |

## 11. Keyboard, accessibility, animation
- Return = default action in sheets and Settings Save. The Run-now alert makes **Cancel** the Return default. Esc cancels sheets and hides the discussions panel. Composer: Enter sends, Shift-Enter newline. Cmd-comma opens Settings. No dedicated Activity shortcut exists (App/PeerSpecCommands.swift has none).
- Info buttons are keyboard focusable; label and hint carry the text. Toolbar button label/tooltip "Activity", id `agent-activity`. Icon-only buttons use Label+iconOnly plus tooltips. List selection exposes the selected trait. Notices combine to "Severity: title. message". Ids use kebab-case (`activity-go-to-chat`, `save-worker-settings`).
- No custom animations; only native popover open/close and spinners. Popover content is kept during close animation, then released; reopening while closing reopens after close. Reduce Motion respected.
- The popover arrow points at the toolbar icon (below it).

## 12. Screenshot vs code drift (build to the code)
| Screenshot(s) | Difference |
|---|---|
| `activity-worker-handoff/activity-arrows.png`, `activity-configuration-narrow.png`, `editing-coordination/*` | Earlier inline layout: header "Agent mode: Single worker (i)" / "Editing mode", text "Resume", "Context" pop-up, inline settings, "Chat xxxx · fixture" line in rows, "Open originating chat", "Move up/Move down", window title "Agent activity". Current code: popover "Activity" with icon buttons and "Go to chat" |
| `composer-refinement/editing-activity-wide.png`, `activity-dropdown/*` (dark, 746x546) | Current design; use as visual reference |
| `*-settings-popover.png` | Current settings popover (586 pt wide at 2x; nominal 560 + chrome) |
| `quit-active-warning.png` | Native macOS alert; web equivalent: modal with centred title/body and two stacked full-width buttons |
| `sequential-queued-receipt*.png`, `worker-receipt-narrow.png`, `actual-worker-composer-dark.png` | Composer receipt line ("Queued · Queue position 1", "Run now", "Show activity"; older "Queued · Paused", "Show worker", "Submit to worker"/"Submit work" label, Refine bottom-left) |

## 13. Icon inventory (SF Symbol -> meaning -> Phosphor -> Lucide)

| SF Symbol | Meaning | Phosphor (regular/light) | Lucide |
|---|---|---|---|
| list.bullet.rectangle | Activity button, empty state | `list-bullets` | `list` or `list-todo` |
| slider.horizontal.3 | Activity settings | `sliders-horizontal` | `sliders-horizontal` |
| play.fill | Resume queue / continue conversation | `play` | `play` |
| pause.fill | Pause queue | `pause` | `pause` |
| stop.fill | Stop Codex / run | `stop` | `square` |
| arrow.triangle.2.circlepath | Worker context menu | `arrows-clockwise` | `refresh-cw` |
| chevron.down, up-down chevrons | Menu / pop-up indicator | `caret-down`, `caret-up-down` | `chevron-down`, `chevrons-up-down` |
| arrow.up / arrow.down | Move earlier/later; send (arrow.up) | `arrow-up`, `arrow-down` | `arrow-up`, `arrow-down` |
| arrow.left / arrow.right | Previous/next question | `arrow-left`, `arrow-right` | `arrow-left`, `arrow-right` |
| xmark | Close, cancel, retire | `x` | `x` |
| info.circle | Info help | `info` | `info` |
| info.circle.fill / exclamationmark.circle.fill / exclamationmark.triangle.fill | Notice severities | `info`, `warning-circle`, `warning` (fill weight) | `info`, `circle-alert`, `triangle-alert` |
| exclamationmark.circle | Blocked queue | `warning-circle` | `circle-alert` |
| clock | Mode change pending | `clock` | `clock` |
| arrow.clockwise | Refresh models, retry | `arrow-clockwise` | `rotate-cw` |
| arrow.uturn.backward | Undo refinement | `arrow-u-up-left` | `undo-2` |
| arrow.triangle.branch | Refining a suggestion | `git-branch` | `git-branch` |
| hand.raised | Review changes (approval) | `hand` | `hand` |
| checkmark.circle(.fill) | Auto-approve, saved, cleanup done | `check-circle` | `circle-check` |
| cpu | Choose/load model | `cpu` | `cpu` |
| doc.text | File in changes list | `file-text` | `file-text` |
| text.badge.xmark | No changes suggested | `file-x` (approx.) | `file-x` |
| questionmark.bubble | Agent question | `chat-circle-dots` | `message-circle-question` |
| circle / largecircle.fill.circle | Radio option | `circle` / `radio-button` | `circle` / `circle-dot` |
| bell / bell.badge.fill | Notifications | `bell` / `bell-ringing` | `bell` / `bell-dot` |
| circle.fill | Unread dot | `circle` (fill) | `circle` (filled) |
| chevron.right | Row disclosure | `caret-right` | `chevron-right` |
| paintpalette | Settings: Appearance | `palette` | `palette` |
| bubble.left.and.bubble.right | Settings: Inline chat | `chats` | `messages-square` |
| puzzlepiece.extension | Capabilities / Plugins | `puzzle-piece` | `puzzle` |
| text.alignleft | Prompts | `text-align-left` | `align-left` |
| wand.and.stars | Prompt refiner / Skills | `magic-wand` | `wand-sparkles` |
| wrench.and.screwdriver | Diagram repair | `wrench` | `wrench` |
| ladybug | Diagnostics | `bug` | `bug` |
| pencil.and.outline | Agent edits | `pencil-simple-line` | `pencil-line` |
| internaldrive | Storage | `hard-drive` | `hard-drive` |
| server.rack | MCP servers | `hard-drives` | `server` |

Icon names should be verified against the installed library versions.

## 14. Behavioural checklist for the reimplementation
1. Snapshot-driven view: queue state is core-owned (revision number). Commands send `revision`/`version` for optimistic concurrency; the UI does not update optimistically; one command in flight at a time (`isSaving` disables controls).
2. Refresh is coalesced: a request during a read repeats once; a failed read shows an inline notice, the next change notice re-reads.
3. Reorder (arrows and drag) goes through one `reorder(jobIds)` command; arrows enable per core flags.
4. Updates (steering) are idempotent: submission id equals steering request id; unknown outcomes are retained and checked before any resend.
5. Closing the panel flushes question drafts and review sessions.
6. Reading Activity never starts an agent.

## 15. UX improvement opportunities (suggestions only; not native behaviour)
- Add a keyboard shortcut/menu item for Activity (none exists), focus the list on open, and support Alt+Up/Down to reorder in the list.
- Show a drag handle and a "Move to top" action; explain disabled arrows with a tooltip reason (for example "Requires a result from the request above").
- In narrow windows use an inline drawer instead of a 560 pt popover; show an "unsaved changes" dot on the sliders button while a draft exists.
- Add status icons/colours beyond orange text, a filter ("Needs attention", "Running", "All"), and relative times with the full timestamp on hover.
- Show elapsed time and context usage in the detail header; add "Copy instruction".
- Replace the Run-now modal with a dismissible inline confirmation that names the overlapping sessions.
- Quit warning: name affected specs/chats with links; offer "Pause queues and quit" as an explicit third choice.
- Question form: progress dots and Ctrl/Cmd+Enter to submit; focus the first unanswered field.
- Make info popovers pinnable and add "Learn more" links; avoid hover-only discovery for touch/pen.
- Provide a Reduce Motion fallback for spinners and check 4.5:1 contrast for caption text on both list panes.
- Consider merging Agent edits, Capabilities and Diagnostics into one "Agent" settings section and using a transient "Settings saved" toast.
