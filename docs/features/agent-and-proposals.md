# Agent and proposals

Codex and Claude Code integration, prompts, skills, refinement, diagram repair and proposal review/acceptance.

The native app offers both enabled providers in the same model menus and preserves provider identity
through defaults, session autosave, diagram repair and worker overrides. Configure installations in
Settings → Providers. Claude Code follows the core's current capabilities: skills, prompt refinement,
compaction and reconciliation remain unavailable. Its sign-in and version failures are
reported explicitly; a model choice never starts a turn or silently switches providers.

## Provider model discovery

Provider model discovery begins at app startup, while agent turns still require Ask agent or Request edit.

In the desktop app (SPEC-014 D12) the app starts one model discovery when it opens (and after Retry or Start fresh), in the background; quitting cancels it. Every window uses that result: a composer opened while it runs shows "Loading models…" and then the models, without a Choose model step and without starting Codex a second time, and a window opened later has them at once. When Codex cannot start, the composer shows the reason as before. **Refresh models** stays manual, and its result is what later windows show. Opening a view never starts a discovery. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core launch_discovery` (Windows), and from `desktop/` `npx vitest run src/features/composer`.

## Codex executable discovery

Codex executable discovery runs without a shell, in a fixed order: the saved path, `$CODEX_INSTALL_DIR/codex`, the official installer locations, the app process’s `PATH`, package-manager locations, then the npm package layout.

- **macOS:** the official locations are `~/.local/bin/codex`, the Codex app bundle and then the ChatGPT app bundle. Both bundles support the current `Contents/Resources/codex-cli/bin/codex` entrypoint and the legacy `Contents/Resources/codex` location. The package-manager locations are `/opt/homebrew/bin/codex` and `/usr/local/bin/codex`. Candidates must be absolute executable files.
- **Windows:** the official location is the Codex desktop app’s package (`app\resources\codex.exe`), newest installed version first. Only `codex.exe` counts on `PATH`. For an npm install (`%APPDATA%\npm` or `NPM_CONFIG_PREFIX`), the native `codex.exe` is found through the `@openai/codex` package’s own metadata. The `codex.cmd`, `codex.bat`, `codex.ps1` and extensionless npm launchers are never run or read, and a saved path naming one is refused. A candidate must be a native executable for the computer’s architecture.

Saved paths take precedence. A missing saved app-bundle binary first follows the relocated entrypoint in the same app; a saved path inside a Codex desktop app package that an update replaced is searched again. Other custom paths remain authoritative, including when unavailable. Discovery, the composer's send check, agent turns, skill listing and prompt refinement all use the executable this resolution finds, so a composer no longer reports "Codex is unavailable" for a moved Codex that discovery found. The saved path in `settings.toml` is not rewritten; the normal configure action persists a new one.

When the selected Codex cannot load your Codex configuration (for example a `config.toml` written by a newer Codex), discovery and agent turns are refused with guidance to update Codex or choose a newer executable; a newer installation further down the order is not used automatically. Focused validation: `./scripts/test-core.sh -p peer-spec-core agent::executable` (macOS) or `cargo test -p peer-spec-core --lib -- agent::executable platform::windows::programs readers_resolve_a_moved_saved_executable` (Windows).

## Optional providers

Every provider is optional, Codex included (SPEC-010 increment 2). Settings → Agent → Providers lists Codex and Claude Code the same way: an on switch; the state (Ready with the version, Not installed, Not signed in, Too old, Unavailable, Off); the program, found automatically (**Find** checks again and says so when no program is found) or chosen with the native file dialog (**Choose…**, then **Reset to automatic**); the models it offers; and, when it cannot run turns, what resolves that (sign-in always happens in the provider itself, never in Peer Spec). Codex is on for every existing installation. A provider that is off starts no program, discovery or check, its models are not offered in the composer, and a turn that names it is refused ("Codex is turned off"); saved choices that name it are kept. With none on, reading and discussions work and the composer says to turn a provider on. The launch loads the status of the providers that are on in the background, so the first window never waits; Settings shows "Checking…" until it is known. Focused validation: `./scripts/test-core.sh -p peer-spec-core provider_settings` and, on Windows, `node scripts/e2e/run.mjs agent-providers`.

## Claude Code provider

Claude Code can answer Ask and Request edit turns beside Codex (SPEC-010 increment 1). It is off until you turn it on in Settings → Agent → Providers; Codex keeps its settings unchanged. Peer Spec runs your own installed and signed-in Claude Code; it never installs, updates or signs in to it and never reads your credentials. Settings finds the native `claude` program without a shell (the saved path, `~/.local/bin`, the `PATH`, then Homebrew or WinGet links; launcher scripts are never run). **Check** runs `claude --version` and `claude auth status` and shows Ready, Not installed, Not signed in or Too old (the oldest supported version is 2.1.296); only the sign-in state and method are read, never the account. While Claude Code is on, its models (Claude Opus 5.5, Sonnet 5.5, Haiku 5.5, efforts low to max) appear in the same model pickers as Codex models; a model stays with its provider.

Each turn starts one Claude Code process in restricted mode (no user or project settings, hooks or MCP servers), with an explicit `dontAsk` permission mode, deny rules for the credential locations of [agent file access](#agent-file-access), and telemetry and error reporting off. A turn in a specification's [agent workspace](#agent-workspace) gets the edit tools (Read, Grep, Glob, Edit, Write) with one allow rule for the workspace folder, and, while [Allow Claude Code to run commands](#claude-code-commands) is on, Bash. A project discussion has no workspace, so its turns get the read-only tools. Claude Code's own permission rules refuse edits outside the workspace; on Windows they were tried with exact, upper-case, 8.3 short-name, forward-slash and junction spellings (commands are the exception, see below). If Claude Code reports another model, extra tools, an MCP server or a non-built-in plugin at session start (for example from managed settings), the turn is refused with what was found. Answers stream; Stop interrupts the turn; the next turn in the discussion resumes the same Claude Code session. Request edit changes files in the workspace and the core derives the suggestion from them, as with Codex. Each run records a matrix (file tools, commands and integrations). Steer now reaches a running Claude Code turn when its session reports message lifecycle events (`msg_lifecycle_v1`, as 2.1.296 does; see [Follow-ups](#follow-ups-send-after-this-turn)); a session that does not has Steer now disabled with the reason. Not yet available with Claude Code: question forms (Claude asks in its answer), `$` skills, prompt refinement, compaction, reconciliation and a separate limits refresh (the context usage and limit events of your own runs are read; see [context usage and account limits](#context-usage-and-account-limits-core-and-host)). A discussion whose context belongs to Codex needs Start new agent context before it uses a Claude model. Claude Code keeps its own session transcripts under `~/.claude/projects/`.

Focused validation (Windows): `cargo build -p peer-spec-core --bin fake-claude` then `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- claude agent::persistence`; from `desktop/` `npx vitest run src/features/settings src/features/composer`. The real-binary proof on Windows is recorded in the [SPEC-016 evidence](../../.specs/SPEC-016-agent-workspace/evidence/README.md).

## Claude Code commands

Settings → Agent → Safety has **Allow Claude Code to run commands** (SPEC-016), **on by default on every platform**; it is stored as `[provider.claude] commands` (absent means on). With it on, Claude Code turns in a workspace also get Bash, so the agent can delete and rename files and run scripts that change the workspace. With it off, Claude Code has only the confined edit tools and is told it cannot delete or rename files. The choice applies from the next turn, also to a context that resumes a session; no notice appears in the composer.

- **macOS:** Bash runs in Claude Code's own sandbox, which allows writes only in the workspace and temporary folders and denies them in the repository and the capture. This is written but not yet run on a Mac; the run's matrix labels those rows Unverified until it is.
- **Windows:** Claude Code has no sandbox on Windows, so Bash runs **unconfined**: a command can change files outside the workspace, including the real repository, without review (it wrote to the repository in the probe). The Settings row carries a **Not sandboxed** tag and its info popover says so, and the run's matrix labels the Bash rows Not sandboxed.
- Codex has no such switch; its sandbox always confines commands to the workspace and scratch folder.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- claude persistence::tests::the_claude_code_section`, and with a real signed-in Claude Code `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored --nocapture real_claude_commands_write_only_the_workspace` (macOS: `./scripts/test-core.sh -p peer-spec-core -- --ignored real_claude_commands_write_only_the_workspace`); from `desktop/` `npx vitest run src/features/settings`. See also [Settings and storage](settings-and-storage.md).

## Agent file access

Codex agents can read local files your account can read, including other checkouts and uncommitted files, without manual context selection, except credential locations: SSH and GPG keys, cloud, container and package-registry credentials, Git credential stores, browser profiles, OS credential stores, provider authentication files, other agents' transcripts, shell histories, and Peer Spec's own database and settings. A turn that may change a specification can write only in its [agent workspace](#agent-workspace) and the run's scratch folder; the live specification, the repository, the capture and every other folder are read-only to it. Agent commands have no network access, and their temporary folders (`TMPDIR`, `TEMP`, `TMP`) point to the run's scratch folder. Peer Spec does not filter the environment: commands get what Codex builds from your own Codex configuration, so set `shell_environment_policy` there if you want fewer variables. The deny list depends on the OS. You can add to it in `containment.json` in the data folder: `{"version": 1, "denied_reads": ["~/secrets", "D:\\keys"]}`. Paths are absolute or start with `~/`. A malformed file, including one with an `environment` list from an earlier development build, refuses agent turns until you fix it. Codex enforces these rules with its own sandbox, which whoever installs Codex sets up; Peer Spec never runs that setup. On Windows, the rules need Codex's elevated sandbox. In unelevated mode, turns are refused with guidance to set up the elevated sandbox in Codex. Windows commands can still reach services on 127.0.0.1, and each run records this limit. Before a session starts, Peer Spec runs its containment probe (`peer-spec-probe`, shipped beside the app) through Codex's sandbox against disposable files: denied reads, writes to the repository, the live specification and the capture, and an outbound connection must be refused, writes to the workspace and scratch must succeed (and the core must be able to read, rename and remove what the sandbox created there), and integrations you switched off must be off. If one of these fails, the turn is refused with the name of the failed property. Known case: Codex 0.160.0 keeps the MCP servers of your Codex configuration enabled when the MCP switch is off, so such turns are refused until this is resolved. The result is reused until Codex, its configuration, the policy version, the probe or the OS release changes. Each run records its enforcement matrix (one row per tool class and property, with its label) and the weakest label; Codex's file tools (`apply_patch`, `view_image`) are labelled provider-enforced. Linux is not verified. MCP servers, plugins and skills keep their switches in Settings → Agent safety, which work before you choose a default model, and web search follows your Codex configuration. In the desktop app, **Check protection** on that page shows the weakest expected label, the policy version, Codex's sandbox state and, under Details, the matrix and the integrations Codex reports; it asks Codex for its settings only and starts no turn. A setting saved in one desktop window updates the others. Discovery, skill listing and schema checks use the same switches as turns. Each run records which integrations were enabled, and those that run outside the command sandbox (MCP servers, plugins, apps, web search, image generation) are labelled not sandboxed.

**Policy version 3** is the only one that runs. A discussion context started under an older version is refused with "Start a new agent context explicitly", and the discussion menu offers Start new agent context, which keeps the posted history. Runs start in the workspace. Codex does not load the repository's `AGENTS.md` files from its read grant, so Peer Spec passes the ones from the repository root down to the specification's parent in the run's context (`peerspec_repository_instructions`): in full on a context's first turn and whenever they changed, and as a short note that they are unchanged otherwise (see [What agents are told](#what-agents-are-told)); the specification folder's own files are in the workspace copy. Ask and Request edit keep repository files read-only; exact specification captures still protect reviewed proposal acceptance. Codex continuity persists across Ask actions and provider processes. The instruction toggle remains removed.

Focused validation: `./scripts/test-core.sh -p peer-spec-core agent::policy agent::continuity providers::codex` (macOS) or `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::policy agent::continuity providers::codex probe` (Windows). The checks with the installed Codex run on test folders only: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored real_windows_probe_passes_on_fixtures` (the probe plan in Codex's sandbox) and `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored real_workspace_thread_writes_only_its_workspace` (a real thread that writes only its workspace; macOS: `./scripts/test-core.sh -p peer-spec-core -- --ignored real_workspace_thread_writes_only_its_workspace`, written, not run). Run the two ignored tests one at a time on a fresh machine.

## Prompt templates

Peer Spec → Settings → Prompts → **Edit comment prompts…** edits the wording of three templates, labelled **/ask messages**, **Messages to your agent** and **Steer**, without requiring Codex discovery. The defaults are written for one composer: the message, the anchor or selection it was written about, and `/ask`, with no wording that presumes a mode. A template you saved keeps its text when the defaults change. Templates are stored in `~/.peerspec/prompts.json` (or the selected data directory), with a sample preview and Restore All Defaults. Include `{{comment}}` exactly once; `{{repository_path}}` and `{{specification_path}}` are optional. Unknown/incomplete variables are rejected, and inserted comment text is never interpreted as another template. Saving affects subsequently admitted actions; an admitted action or queued steering request retains its wording. Configuration stays in the file; immutable run evidence may retain the rendered input.

## What agents are told

Every agent gets the same stable **instructions**. They state the environment as facts rather than steps: what the private copy of the specification is, how its differences become one proposed change that is reviewed (or applied by auto-accept), that everyone in the discussion sees the answer, what is denied, and the output (an answer, and a proposal only when the copy changed). They do not fix answering versus changing: the agent decides from the message, and under `/ask`, or where the core offers no edits, only an answer is accepted. They name no path, so they are identical for every turn and cache as the start of the prompt. Each turn adds a short **turn context**: the paths, who wrote the message and to whom it was addressed, who is in the discussion and what changed in the copy since the agent's last turn. The repository's `AGENTS.md` files are included in full on a context's first turn and whenever they changed, and as a short note otherwise.

You cannot edit the instructions, and Settings shows no copy of them (SPEC-020 D12); the run's **Instructions sent** panel shows exactly what a run received (see [Instructions sent](discussions.md#instructions-sent)). The containment facts keep their meaning and the containment policy version stays 3. The instructions are part of a Codex context's continuity boundary, so a discussion whose Codex context started under the earlier wording is refused once with "Peer Spec's agent instructions changed. Start a new agent context explicitly; the discussion and its messages stay."; a Claude Code context records only the contract and the policy version and continues.

Replaying 42 recorded and written messages on real Codex raised the correct answer-or-change decisions from 22 to 40 and cut wrong edits from 21 to 0 ([replay evidence](../../.specs/SPEC-020-agent-conversation-model/evidence/instructions-replay.md)). Not validated: the token effect over several turns and its caching, the Claude Code provider, and macOS.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::continuity agent::instructions agent::capture providers::codex wire::`; from `desktop/`, `npx vitest run src/features/agent src/features/settings`.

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

## Auto-accept and held changes

Auto-accept applies a completed change without an Accept step. Settings › Agent › Edits › **Auto-accept agent changes** is the app default; the Discussions panel's ⋯ menu **Auto-accept edits** overrides it for one specification. The core resolves the choice when an edit request is admitted.

Two kinds of change are held for review even then, so a person decides them: a change that **deletes or renames a file**, and a **large change** (at least a quarter of a document's lines, and at least ten lines, added or removed, or a comparison too large to tell). Design documents (`design.md` and files under `design/`) follow these same rules; changing one no longer causes a hold by itself. Conflicts still leave changes for review. The first held rule that applies is the reason. Auto-accept records the reason with the proposal when it holds one, in the `held_proposals` table, and the change card reads that record: only a change auto-accept actually held says "Held: …", never a change from a run that did not use auto-accept or one whose reconciliation withdrew it. Existing pending changes, including recorded design-document holds from earlier builds, remain pending until a person decides them. The large-change thresholds have not been tested against recent applied changes.

**Schema 33** adds `held_proposals` with one transactional upgrade from schema 32 that keeps existing data. Older builds cannot open the upgraded store. The composer's saved choices store the recipient (To) in place of the earlier mode; there is no migration, and a saved choice without a valid recipient is refused with an error instead of defaulting (SPEC-020 D13), which older builds cannot read either.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::held storage conversations::preferences`; see also the change card scenarios in [Change cards](discussions.md#change-cards).

On macOS, validate the auto-accept policy with `./scripts/test-core.sh -p peer-spec-core --lib review::held` and `./scripts/test-core.sh -p peer-spec-core --lib agent::output::tests` (design edits, deletion holds, conflicts and retained held reasons).

## Agent workspace

A turn that may change a specification does not return its edits in a structured result (SPEC-016). The core gives the agent's context a **workspace**: a private copy of the specification under the app data folder, which the agent edits with its own tools. The live files change only through review and acceptance, as before. Ask turns and ordinary agent turns on a specification also run in the workspace; project discussions have none.

- **Before each turn** the copy is reset to the specification's current files with the entries of the discussion's pending suggestion applied, so the agent revises it. Files whose size, time and file identity did not change are not read again. Edits made in the copy outside a collected turn are discarded and listed.
- **After the turn** the core compares the copy with the files it was made from, whatever the agent used: modified, added and deleted files, and a deleted and an added file with identical bytes are one rename. Entries must be valid specification paths of UTF-8 text without links, at most 2 MiB each; links, non-text and larger files, folders the core never collects, names it cannot use and a file replaced by a folder (or the reverse) are left out and listed under **Not included in the suggestion**. A set above 2,000 files or 4 MiB gives an answer without a suggestion and says why. A specification above 2,000 files or 200 MiB cannot be edited by an agent.
- **Acceptance** installs deletions, then changes, then additions through the same journalled steps, with the same conflict and recovery rules per file kind (see [Recovery blockers](#recovery-blockers)); an accepted deletion refreshes the specification's documents.
- **Cleanup.** The workspace is removed when its context closes (Start new agent context, Start fresh, discussion deletion). Storage maintenance removes the workspaces of contexts that are no longer current and, beyond 2 GiB or 20 idle copies, the oldest idle ones; one with a running turn or changes not yet decided is kept. Settings → Storage shows **Agent workspaces**.
- **Staging.** Acceptance stages files inside each specification's `.peer-spec/<operation ID>/` directory. After the source result commits, verified redundant copies and the empty operation directory are removed automatically; interrupted cleanup retries on restart or source recovery. Source history stays in the app's object store. Changed files, unknown contents and unresolved recovery are retained with diagnostics. `.peer-spec` is excluded from document discovery and source captures.
- **Diffs.** Proposal diffs support documents up to the 2 MiB UTF-8 limit, including files over 2,000 lines, in inline suggestions and full review. Matching has a 250 ms budget; difficult comparisons may show broader replacement blocks while retaining every source byte. Exact Before/After views remain available.
- **Schema.** SPEC-016 raises the schema to 28 with one transactional upgrade from 27; retained proposals keep their replacements and digests. Older builds cannot open upgraded state.

Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::workspace review::source_changes review::preview review::recovery_tests` (macOS, which also runs the atomic-exchange rows: `./scripts/test-core.sh -p peer-spec-core review::recovery_tests review::source_changes review::preview workspace`). See the [SPEC-016 evidence](../../.specs/SPEC-016-agent-workspace/evidence/README.md) for what ran and what did not.

## Changed targets during review

Suggestions validate only their affected documents. Changes to other files do not warn or block acceptance. When an affected file changes, review recalculates non-conflicting line edits against its current bytes and shows a warning with the updated diff. Accept binds that exact preview; another target change requires refreshed review. Overlapping or ambiguous passages remain blocked. Original proposal evidence and journalled application bytes remain separate for recovery.

## Suggestion history

Suggestions appear after the message that proposed them. Posting another message does not reject anything (SPEC-016): outstanding suggestions collapse into expandable history but stay pending, so Accept and Reject remain available. The agent's next turn starts from the pending suggestion's files in its workspace and its suggestion replaces the pending one as a revision; the earlier one stays in history. In the ordered modes (**Separate sessions, edits in order** and **One session**), a follow-up whose earlier request is waiting for review is a revision job: it runs next, and when it publishes it marks the waiting request **Replaced by a newer request**; requests that required the earlier one then wait for the revision. If the revision publishes nothing, the earlier suggestion stays pending. A suggestion that started from changes of one rejected meanwhile says it may still contain them. Rejecting is always an explicit action. Accepted suggestions also collapse. Focused validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- conversations::post agent::scheduling agent::workspace`.

## Automatic proposal refresh and block review

Completed proposing runs automatically refresh inline diffs and review controls, including unopened conversations. Accept beside a changed block applies only that block; Accept all applies all remaining changes in that proposal across its files. Reject preserves already accepted blocks, and Resolve changes only discussion status. These actions share current previews across chat, reader and full review, with visible application errors. Schema 8 transactionally upgrades schema 7 while retaining proposal evidence and every source-operation journal; older builds cannot open the upgraded state. See [automatic proposal and block review validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/automatic-proposal-block-review.md).

## Editing modes and the Activity dropdown

Each specification has its own **Activity** dropdown anchored below the toolbar icon, with the same native arrow as Notifications. Settings → Agent edits offers **Agent mode** for the open specification: **Parallel** (the default), **Sequential**, or **Single worker**; a mode change takes effect immediately when idle, or after existing queued work, active sessions and review finish. The first editing request in a new chat waits during the transition; updates to already queued chats and personal Ask remain available. Activity shows the current mode and any pending switch. Different specifications can work concurrently within the existing four-provider limit. Sequential and Single worker queue each chat once; additional submissions update that waiting work at the same position. Both capture fresh source and the latest bounded originating-chat context at dispatch, including comments and Ask replies. Their composer receipt shows **Queued** and the queue position. **Run now** explicitly runs an independent waiting Sequential request in parallel after a conflict warning; required-result dependencies still wait and the specification stays Sequential. The composer offers Comment / Ask / Agent in Parallel and Sequential. Single worker offers Comment / Ask / Submit work. **Submit work** sends the exact nonempty draft directly to the worker through the primary Send button or Enter; **Refine** remains optional before sending. Ask stays in the personal session. The worker receives the explicitly submitted request and its originating-chat context while keeping its provider context separate from the personal session; unrelated discussions remain excluded. Empty input never resubmits an old worker request. Posting Comment starts no provider.

## Activity history and queue control

The dropdown shows inline retained changes for the selected request alongside submitted instructions, dates/times, original chats, questions, source outcomes and review decisions, with newest submissions first. Queue position remains explicit and independent of chronological history. **Go to chat** opens attached inline discussions at their document passage; unattached discussions remain in the browser. The composer's run controls offer **Show activity**, beside **Instructions sent** and **Run details**; queued Sequential work offers **Run now** when eligible. Historical diagnostics belong in the inspector. Waiting requests can be reordered with the selected item’s up/down arrows beside the Requests count, revised or removed; revision retains the original input. Review and partial acceptance hold subsequent requests. Failed or rejected work pauses the queue and identifies the request needing attention (removed and stopped work no longer does; see [Blocked queues](#blocked-queues)); **Skip and resume** does not satisfy a declared prerequisite. Restored queues require **Resume**. Admission is limited to 100 unsettled requests and 8 MiB of retained input per specification. Waiting requests consume no provider slots.

## Activity settings and conflict handling

Use the dropdown’s **Activity settings** button for specification overrides, or Settings → **Agent edits** for defaults. Conflict handling is separate from approval: **Review changed targets** retains existing behavior; **Merge independent changes** permits checked line merging; **Merge and reconcile overlap** allows one additional model turn against current source. Automatic application still requires the request’s captured **Auto-approve changes** choice. Contradictory requirements or missing evidence remain visible for a human decision. Fresh/Compact context commands apply to the next explicit worker submission and do not launch work themselves. See [coordination implementation and validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/editing-coordination.md).

In the native app, open **Agent status → Activity → Activity settings**. Cancel and Save keep Activity open. Closing Agent status or navigating Home dismisses its Activity and settings popovers; they can be reopened without restarting the app. Run `scripts/test-native-adaptation.sh --activity-settings-only` for the nested popover lifecycle regression in wide/light and narrow/dark production windows, including checks that these actions neither start an agent nor change source files.

## Activity and worker handoff validation

See [Activity and contextual worker handoff validation](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/activity-worker-handoff.md) for the follow-up checks.

## Activity presentation and inline chat persistence

Activity uses a compact description of the specification's execution mode. Its settings open below the icon in a native popover over retained history. Worker context, model and reasoning controls follow the selected mode and appear only for Single worker, including while an older mode finishes. The inactivity timeout appears only when context reuse is enabled. Requests header arrows move the selected queued request while dated history retains its order. Older runs whose discussions were deleted remain visible with “Time unavailable”; an absent timestamp no longer blocks Activity or Agent send. The inline chat list's pin and explicit expand/collapse choices save immediately in `presentation.json` and survive app launches, alongside appearance and catalog ordering. Opening a specific chat can reveal the list temporarily without changing the saved disclosure choice. The rail's Escape handler closes the selected chat first; otherwise it saves the collapsed choice. Run `scripts/test-native-reader-rail.sh --disclosure-persistence-only` for restart and save-failure checks. Run progress, steering receipts and Activity update from the core's change notices; nothing polls. Activity re-reads a specification's queue when the core announces a change to it, so mounted session lists and composers stay current without per-chat checks, and it re-reads run progress and update receipts only while its dropdown is open or a composer shows that queue. A failed read is shown in place and later notices keep updating it. When a queue's dispatcher stops without recording a pause, Activity shows why until the queue is resumed. Small session-list numbers show queue order and update after reorder, cancel and dispatch. Personal streaming follows each active turn's notices and refreshes Activity on admission, stop and completion. The [performance audit](../../.specs/SPEC-001-local-macos-workbench/evidence/reports/activity-performance-audit.md) records remaining optimization opportunities.

## Native containment evidence

The native composer's **Run details** and Activity request details show the recorded provider,
operating system, policy and probe version, the weakest containment label, and each tool class's
properties. **Unverified**, **Partial**, and **Not sandboxed** stay explicit; a property says whether
the enforcement probe checked it, and any recorded loopback network risk is shown. Integrations
include their effective state and enforcement label. Missing run evidence is shown as unavailable
until the provider context opens. Settings → Capabilities → **Agent containment** shows the expected
matrix for new contexts from a metadata read; it does not run a turn or an enforcement probe.

An older discussion context keeps its recorded policy. A notice beside **Start new agent context**
names its current and available policy versions. Starting a new context keeps the posted history
and applies the newer policy to the next turn.

## Blocked queues

If a queued request blocks later work, Activity identifies the blocking status and offers **Show request**. **Skip request** marks only the first blocking failed, rejected or unanswered request as skipped and keeps the queue paused; its posted messages and original run history stay. After the last blocker is skipped, the pause becomes a voluntary pause and **Resume** starts waiting work. **Skip and resume** marks the listed blockers as skipped and resumes other queued work. Old parallel-session failures remain in history and do not trigger this queue warning. The core decides the blocker: a request that needs attention, needs recovery, or needs resubmission each blocks the queue with its own explanation, and **Skip and resume** is offered only for requests that need attention.

Only a failure, a rejected result, a request that needs your answer or a source recovery pauses the queue (since 2026-10-06, SPEC-008 D41). Removing a waiting request skips it ("Removed before it started"), and stopping a running one (Stop, or Quit) ends it as stopped; neither pauses, and the next request starts. A failed, rejected, stopped or unanswered request can be retried (`retry_editing_job`): the same instruction runs again at the same place, and the queue resumes when nothing else holds it and you did not pause it. A request whose required result can no longer arrive (its prerequisite was removed, skipped or ended without a result) fails with that reason when it reaches the head, so Retry (without the prerequisite) or Skip and resume is offered instead of a silent hold. An unavailable specification, a closed project or a source change in progress makes the next request wait rather than pause; a waiting request whose discussion was deleted is withdrawn. The pause carries a typed reason (paused by you, after a restart, the queue could not be restored, a request failed, a result was rejected, a request needs an answer, recovery, resubmission, or a dispatch failure with its diagnostic), and a restart or quit keeps an earlier reason. Resuming a queue also clears "The editing queue could not be restored". Native Activity uses the core's `canRevise`, `canRetry`, prerequisite choices and typed pause reason.
**Retry** is available in the request details and the originating composer's receipt. Stopped requests
remain in history as **Stopped**; removed requests remain **Skipped**. The Activity toolbar shows
an attention indicator for the core's `needsAttention`, including a restart pause. **Compact before
next request** is disabled with an explanation when no worker provider is configured or the provider
cannot compact; fresh context remains available.

Run `./scripts/test-core.sh -p peer-spec-core agent::scheduling` for these rules. After rebuilding,
run `./scripts/test-native-proposals.sh --editing-coordination-only` for revision, removal, Retry and
blocked-request controls, `./scripts/test-native-proposals.sh --activity-startup-only` for the restart
pause and explicit Resume, and `./scripts/test-native-proposals.sh --sequential-run-now-only` for
Run now and prerequisite guards. Each also checks that the native containment matrix keeps unverified
properties, residual risks and unsandboxed integrations explicit.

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

## Agent runs in the desktop app

The desktop app (`desktop/`, [Discussions in the desktop app](discussions.md#discussions-in-the-desktop-app)) shows the agent's work in the composer of every presentation (the Discussions panel, the floating composer at a target and the detached window); everything shown is the core's, delivered by `RunChanged` and `SteeringChanged` notices, never polled.

- **Run line.** While a turn is active: a spinner and **Preparing the agent**, **Waiting for your answer** or **Applying changes** (announced politely when it changes; a running turn has none, the transcript says it is cooking), the model and effort in the tooltip, and an info icon for the run details. The agent's work steps are not in the composer: the discussion transcript shows them under the agent's name (see below), and the agent's interim message appears here in a quiet scroll box of at most 150 px. A stopped or interrupted run keeps its partial answer in a selectable scroll box of at most 150 px (a keyboard-reachable region named "Agent provisional response"); the core's "Preparing response and suggested changes…" placeholder is never kept as one. A run that ended with an error (failed, or interrupted or stopped with a reason) is the failed state of its work line in the transcript, where "Cooking…" was (see [Discussions](discussions.md)): **Failed** in red, opened, the reason with **Retry**, **Open settings** and **Dismiss**. The composer then shows neither a caption with the model and effort nor the error, only **Instructions sent** and the info icon. Dismiss removes the failure from the thread and the discussion no longer needs you. A completed turn adds nothing above the composer, since its answer is in the transcript. After any other turn ends the line stays as one quiet caption (**Stopped**, **Interrupted** or **Queued**, the model and effort), so its details remain reachable; a completed turn shows no caption, only the info icon (its model is in the run details).
- **Run details.** A compact info icon replaces the persistent text button in the desktop run line. Resting the pointer on it or activating it opens a popover (a click keeps it open until Escape or a click outside) with the model and effort (and what was requested, if different), the enforcement matrix the core recorded when the provider session opened (each tool class and property with its label and whether the probe checked it), the integrations and their labels, the weakest label, and what each label means: OS-enforced, Partial (the documented gap, for example commands on Windows can still reach services on 127.0.0.1), Provider-enforced (only Codex's own checks; the residual risk is documented under Agent file access above), Unverified and Not sandboxed. A run that never opened its session (a refused turn) has no record and says so. Containment labels appear only in the info details. The labels and the weakest label are read from the core; the interface only names them. Focused regression check: in `desktop/`, run `npm test -- src/features/agent/AgentRunArea.test.ts`.
- **Questions.** A turn that asks shows the question form: **The agent is waiting for your answer**, **Answer when ready · agent is continuing** or **Answer requested**, one question at a time with "n of m" in its header, the provider's options as numbered rows (keys 1 to 9 choose), **Something else…** as the next numbered row when the question takes free text, which opens the answer field, and **Previous** on the left with **Next** on the right once the question is answered (Enter in a nonempty answer also advances, never during IME composition). Answers are saved after a 150 ms pause through the core and kept through navigation; **Retry save** appears after a failed save. **Send answers** (or **Post answers**, when the turn ended and an asynchronous question's answers become a comment) sends exactly the saved revision, **Stop** stops the turn, and the caption says where the answers stand (queued, delivered, delivery uncertain, posted).
- **Stop and steering.** While the discussion's own turn runs, a labelled **Stop** button (Esc) sits beside Send for the whole turn; Enter keeps a message to your agent as a follow-up for the next turn (see Follow-ups below), and **Steer now** or Ctrl+Enter (⌘Return) keeps it as a follow-up and hands it to the running turn at once (disabled with the core's reason where the provider session takes no messages). Its row reads **Sending** until the agent confirms it; a delivery that was not confirmed is held and never sent again automatically. A refused Stop shows the core's reason.
- **Continue conversation.** With To on Your agent and an empty draft, **Continue conversation** (a play button) replaces Send: it asks your agent to respond to what was written since its last turn without posting another message, under its own run identity. If the core did not acknowledge it, **Agent action pending** stays with **Retry agent action** (the same identity, so no second run starts) and, once the core is known not to have it, **Retire agent action**.
- **Instructions sent.** The run line has a small button that opens exactly what the run's agent received, read-only (see [Instructions sent](discussions.md#instructions-sent)).
- **Refusals.** A turn the core refuses is shown with its text and never retried around: Codex not set up, an untrusted project, or the property of the containment policy that failed its probe. On Windows a real turn passes containment only with Codex's elevated sandbox (see Agent file access).
- **Agent status (SPEC-014 T3, SPEC-015).** One title-bar button replaces the bell and Activity button. It is a quiet glyph when idle and otherwise reads "N need you · N running" (shortened to the counts in a narrow window). Its popover, **Agent work** (all projects, **Ctrl+Shift+A**), lists **Needs you · N** (questions and changes to review together, plus Failed and Paused), **Working · N** (Stop for active runs), and **Replies** (unread agent replies; the prototype's Done today needs a completion time the core does not report yet), each only when it has rows, using Home's row component and wording. Selecting a row opens the discussion where it lives: a project discussion on its project page, a specification discussion selected in the Discussions panel, or an anchored discussion at its passage. Replies only refresh state; they never open anything or steal focus. Reduce Motion uses a static glyph.

Not in the desktop app yet: refining a suggestion, the Start new agent context entry and the newer-protection notice, and Settings' containment section. Validate with `npm test` in `desktop/` (`runPresentation.test.ts`, `questionSession.test.ts`, `agentStatusModel.test.ts`, `AgentStatus.test.ts`, `composerAdvice.test.ts`, `entityCache.test.ts`), `cargo test -p peer-spec-desktop` (the command list, capabilities and generated bindings) and `cargo test -p peer-spec-core --lib wire`; none of it has been checked on screen.

## Agent runs in project discussions

A discussion owned by a project (SPEC-014, no specification yet) takes agent turns. The desktop app starts one from Home's start composer or a project's page (SPEC-014 T5).

- **Working directory.** The run starts in the repository root: the Git root above the project folder, or the project folder when it is not in a Git repository. The containment policy is unchanged; the repository is read-only, and the agent is told that the discussion belongs to the project, that no specification exists yet and that source paths are repository-relative.
- **Trust.** An untrusted project refuses the turn with "Trust project" guidance before anything is posted and before any provider starts; skill discovery for it is refused the same way. A removed project refuses new turns until it is added again.
- **Capture.** The run's capture freezes the discussion, the project, its identity and its configured specification roots; it copies no source. Runs are never applied automatically and never enter an editing queue.
- **Turn lifecycle.** Questions, Stop, Steer now, follow-ups, provider titles and restart recovery work as in a specification discussion.
- **Skills.** Discovery runs at the repository root, so Codex lists that repository's skills (labelled with the project's name) and the personal ones; a `$` mention is validated and pinned at send as usual.
- **Citations.** A cited path is repository-relative (an absolute path inside the repository also works); a file inside a registered specification of the same project opens in that specification. Paths outside the repository, excluded directories and symbolic links are refused; bare filenames are not searched in a specification.
- **Agent mode.** An Agent turn there may end with a creation proposal (see below); it never edits a project file, and a worker request is refused. A project discussion's composer sends to your agent (its To chip offers nothing else) and words its empty input "Describe the specification you want".
- **Inbox and Agent Status.** A project run's question, failure, work and unread reply place its discussion in the same groups as a specification discussion's, announced by a group notice that names the project and no specification (SPEC-014 T4c).

Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- agent::project_run_tests agent::repository` and `pwsh scripts/test-core.ps1 -p peer-spec-core --test project_trust --test references` (macOS: `./scripts/test-core.sh -p peer-spec-core project_run_tests`).

## Follow-ups: send after this turn

While the agent works on a discussion's turn you can keep writing (SPEC-008 D42, `desktop/DESIGN.md` 61). In the native macOS and desktop apps **Enter** keeps the message as a follow-up for the next turn and **Ctrl+Enter** (⌘Return) steers the running turn now. Follow-ups belong to the discussion, not to the window: the core keeps them in order across navigation and windows. The discussion's turn is its own run, and in One session also the worker's run of a request it queued (SPEC-016 D22): a message written while the worker edits for this discussion waits for that run as a follow-up instead of queueing another request.

- **Batching.** A message with the same kind (answer only, or not) and model as the last waiting follow-up is added to it after a blank line, so the pending row shows exactly what will be posted. A discussion keeps at most 20 follow-ups of at most 64 KiB each. With no turn running and nothing waiting, Enter sends as usual.
- **Delivery.** When the turn completes, the first waiting follow-up is posted as your message and acted on as its mode says (Ask starts a turn; Agent follows the specification's agent mode and may wait in its queue); the others wait for that turn. When the turn is stopped, fails, ends with a question for you, or Peer Spec restarts, waiting follow-ups are **Held** with the reason and are never sent automatically; a delivery the core refuses (for example all agent slots busy, an untrusted project or a pending mode change) is held with the refusal.
- **Actions.** Each follow-up is a row above the composer with **Edit** (takes it back into the composer, after what you typed), **Steer now** (on every row, waiting or held, while the turn runs) or **Send now**, and **Remove**. **Up** in the empty composer edits the newest one; **Esc** in the empty composer stops the turn.
- **Steer now** (SPEC-016 DD-13a, every provider). It hands that row to the running turn, which takes it at its next step without being interrupted. The row shows **Sending** and cannot be edited, removed or sent again; the message is posted (with the row's identity, at that point of the discussion) only when the agent confirms it took it: Codex's acknowledgement of `turn/steer`, or Claude Code's `started` event for the message. A message Claude Code had not started when the agent began its final answer is cancelled, and a confirmed cancel returns the row to the list, where it starts the next turn as any waiting row does. A delivery that was never confirmed (an unanswered or refused cancel, a start after the turn ended, a stop while sending) holds the row as **Held: not sent** with the reason; it is never sent again automatically. A Claude Code session that reports no message lifecycle events takes no messages: Steer now is disabled with the core's reason as its tooltip and the row waits for the next turn.

The native composer preserves skill validation, the saved draft revision and the frozen submission identity when queueing. After an uncertain acknowledgement, Send checks the same request again. Validate native queueing, batching, stale removal, draft transfer and held reasons with `./scripts/test-native-conversations.sh --follow-ups-only`; core delivery checks use `./scripts/test-core.sh -p peer-spec-core follow_ups` (Windows: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- follow_ups steering providers::claude`). In `desktop/`, use `npx vitest run src/features/composer`. On the real window: `pwsh scripts/run-desktop.ps1 -BuildOnly`, then `node scripts/e2e/run.mjs steer-now` (fake Codex and fake Claude Code; captures at 1200×800 in light and dark).

## Editing coordination in the desktop app

After an interrupted application step, restart releases the abandoned run and dispatcher leases, pauses the queue, and marks the interrupted ordered request as **Recovery required**. It retains its captured input and leaves subsequent requests queued; it does not replay the interrupted edit. Focused core check: `./scripts/test-core.sh -p peer-spec-core scn_251` (on Windows, use the MSVC and reviewed SQLite core-test wrapper).

The desktop app shows a specification's agent mode and request queue in Activity and beside each composer; every eligibility value (which request may be revised, retried or removed, why the queue is paused, whether it needs attention) is a field the core returns, and the view follows `EditingChanged` and `RecoveryChanged` notices (and the runs of its requests) without polling. Since 2026-10-06 (SPEC-008 D41, `desktop/DESIGN.md` 60) the desktop queue works like Claude Code's queued messages.

- **Agent mode.** Chosen in the Discussions panel's ⋯ menu (and the Agent work footer): **Separate sessions** (each discussion's agent edits independently; the default), **Separate sessions, edits in order** (edit requests wait in a queue and run in order, each after the previous result is reviewed) or **One session** (see Durable agent status below). Ask always runs at once in the two separate-session modes. The pending caption reads "Current: ... Existing work will finish before switching."
- **Pending requests.** A discussion's waiting requests appear right above its composer as compact items ("Queued · n") that run on their own when the queue reaches them. **Edit** takes a request out of the queue and puts its text back into the composer (before anything already typed), ready to change and send again; **Remove** takes it out of the queue. Neither pauses anything; the posted comment stays in the discussion. A request that needs attention keeps its status line (for example **Waiting for review**, **Failed**, **Stopped**) with **Retry** when the core allows it. Running work and applied changes are represented in the transcript and change cards, without another Running or Applied row. **Show activity** sits beside **Instructions sent** and **Run details** (not in a detached window, which has no Activity). A waiting request's position is also a small badge on its row in the discussion list and on its tab on a block. Focused checks from `desktop/`: `npx vitest run src/features/editing/EditingReceipt.test.ts src/features/agent/AgentRunArea.test.ts`.
- **Paused queue.** A failure, a rejected result, a question, a recovery, a restart or your Pause pauses the queue. The indicator stays in Activity and above every composer the pause affects, with the reason ("Queue paused: a request failed", "Queue paused after restart", …), how to continue, **Show request**, **Retry** (the failed or rejected request runs again; the queue resumes), **Skip request** (skip one settled blocker while keeping the queue paused), and **Skip and resume** (skip the blockers and continue); a pause without skippable blockers offers **Resume**. Agent Status counts discussions held by the queue in Needs you; a voluntary Pause without a blocking request is shown in the specification footer. Stop on a running request does not pause the queue.
- **Edit history.** The shown specification's Agent work footer and the Discussions panel's ⋯ menu offer **Edit history…**; the footer also has **Agent mode** and **Pause** / **Resume**. Edit history opens the existing queue and history in a 720 by 520 dialog, with Options, paused reasons, job instructions, streamed output, retained changes, questions, Retry, revision, Stop, Remove and Go to chat. Receipts and Ctrl+Shift+N open the same dialog (Ctrl+Shift+A opens Agent work). Close or Escape dismisses it. On Home there is no specification footer.

- **Options.** **Options** opens Activity settings for the specification: conflict handling. Changes are a draft until **Save**; **Cancel** discards them and **Use app default** removes the override.
- **Settings.** Settings › Agent › Edits holds only the app defaults (auto-accept, conflict handling and the default mode for new specifications); the shown specification's own mode is in the Discussions panel's ⋯ menu.

Activity and edit history can read older agent admissions whose captured messages do not record a person's identity. Those identities stay unrecorded; reading never rewrites the admission or its digest. Validate with `./scripts/test-core.sh -p peer-spec-core --lib scheduling_activity_reads_admissions_without_captured_authors_without_rewriting_them` and `./scripts/test-core.sh -p peer-spec-core --lib legacy_message_authorship_stays_unrecorded`.

Not offered in the desktop app (the core keeps them, and the native app still has them): reordering the queue, Run now, choosing a prerequisite, Single worker with its worker context and settings, and sending a live update to a running request. Validate with `npm test` in `desktop/` (`editingModel.test.ts`, `editingStore.test.ts`, `PendingRequests.test.ts`, `composerSession.test.ts`) and `cargo test -p peer-spec-desktop` (the command list, capabilities and generated bindings); none of it has been checked on screen.

## Reviewing suggestions in the desktop app

A discussion's suggestions appear under its transcript, above the composer, in every presentation (the Discussions panel, the floating composer and the detached window), oldest first, as change cards (see [Change cards](discussions.md#change-cards): a row for each changed file with "+n −m", its lines opening below the row, applied cards folding once the chat has moved on, held changes with their reason); **More suggestions** loads the rest of a long history. A rejected suggestion is a one-line record with **Review exact source**. Detached discussion windows retain exact-source review; they have no cross-window document navigation. A diagnostic or failed decision stays visible. Resolving a discussion remains separate from deciding its source changes.

The document shows nothing of a pending change until a review starts (SPEC-020 D8). **Open in review** on a card opens the review page; its **In document** button opens the first changed file at the change and starts the review. While it lasts, outstanding suggestions from the specification's Review-attention discussions appear at the blocks the core placed them on. Placement must name the exact shown document revision; outdated or unplaceable passages offer **Review exact source** instead. Compact buttons accept one block when the core offers that decision, otherwise the whole suggestion. **Reject** beside a block rejects its whole suggestion across all files; already accepted blocks stay. The core has no block-rejection operation. Inserting and removing slots uses the reader's live-refresh anchor to retain the reading position. Source mode has no slots.

The desktop finds a specification's suggestions through the core's `outstanding_proposals` read
(current pending or conflicted versions and the files they still change, including resolved
discussions, from one database snapshot and without reading source), not through discussion
attention. The same read puts the change dots on the document bar's tabs. Focused check:
`pwsh scripts/test-core.ps1 -p peer-spec-core outstanding_proposals`.

While a review lasts the review bar floats at the bottom of the document as a pill: "Change N of M" with "k left · file" under it (its tooltip names the changes by file, for example “4 changes in requirements.md
· 2 changes in design.md”), **Reject R** and **Accept A** for the focused change, **Accept all**, **Done** (which ends the review) and **Reject all** in its ⋯ menu. **Previous** and **Next** move through core span order within document
inventory order, opening another document when needed. `[` and `]` do the same when focus is in
host reader controls and outside a text field; today's sandboxed document frame cannot forward
those shortcuts. **Accept all N** names all outstanding changes and files in this specification;
**Reject all** names its outstanding suggestions. These are sequential existing core decisions,
not one transaction: a refusal stops the remaining decisions and stays visible. **Show in Read**
switches out of Source. Controls use semantic buttons and polite decision announcements, with no review animation;
an inline change is a ring card with "Agent · suggested change", **In discussion**, **Reject** and **Accept**.

**Open in review** (and **Review exact source** on a one-line record) opens today's Full review: the suggestion's state, “Revised suggestion”
for a reconciliation successor, rationale, file pop-up, Changes, Before, After and (when retained)
Current, an **In document** button, zoom, block acceptance, Reject, Refresh and Accept all. Activity's Full review remains
available as well.

Which decisions are possible, and why not, comes from the core (`proposal_presentation`); every
decision carries the exact evidence shown, and the core checks it again. After a decision the
suggestion is read again. A failed decision is reconciled by reading it again, but never advances
review navigation or continues bulk decisions. When the core refuses an acceptance because the
volume cannot be written safely, accepting is unavailable with its reason; Reject stays available
and exact-source Refresh asks again. Not in the desktop app yet: the Preview view of Full review,
cross-window Show in document, frame-focused bracket shortcuts, and write availability before
an acceptance is tried (SPEC-008 T1.8).

Focused validation, from `desktop/`: `npm run typecheck`, `npm run lint`, and
`npx vitest run src/features/review src/features/reader src/features/discussions`. No app or e2e
harness was run for this increment, and the SPEC-020 scenarios (`review`, `review-added-deleted`, `change-card-folding`, `change-card-held`) pass on Windows (2026-10-16); light/dark appearance, narrow windows, focus, accessibility
and reading-position behavior still need a mounted check. The `review` e2e scenario uses the
repository's scripted fake Codex executable, with no real provider; see
[the harness prerequisites](../../scripts/e2e/README.md).

### Added, deleted and renamed files in review (desktop)

A suggestion can add, delete or rename files besides changing them (SPEC-016). Every review surface
names the kind: **New file**, **Deleted file** and **Renamed from {old name}**. An added or deleted
file is one whole-file block that shows its full text (tinted like added or removed lines), and a
rename is one block with both names; each is accepted as a block with the block's **Accept**, while
**Reject** still rejects the whole suggestion. The review bar counts and steps over these blocks
after the document's passages (`[`, `]`, `J`, `K`, **A**, **R** and **Accept all N changes in M
files** all include them) and, while one is focused, shows its kind, path and **Review exact
source** under the position. An added file has no document yet, so it is reviewed in the bar and
Full review without a tab; accepting it offers **Open {file}** above the reader (also when no
document is shown). A deleted file's document shows “Deleted file: accepting the pending suggestion
removes this document”, a renamed one “renames this document to …”, and a document that no longer
exists is closed once the acceptance is applied. The Activity changes view lists the same kinds. A
suggestion that started from changes of one that was rejected meanwhile says “May still contain
changes from the rejected suggestion”.

A run's result lists what its agent copy left out under **Not included in the suggestion**: files the
core did not collect, with the reason (links, non-text files, files over 2 MiB, never-collected
folders, unusable names), files discarded before the turn (“Discarded: edits made outside a collected
turn”), and notices when the copy was recreated or an earlier suggestion's changes could not be
carried over. A request replaced by a newer one reads **Replaced by a newer request**.

### Revert (desktop)

Revert undoes an applied suggestion (SPEC-016). The core composes the suggestion's applied operations per
file, checks that every file still holds the bytes the suggestion wrote (and, where recorded, the same file
identity), and publishes and accepts the inverse in one step: modified files get their earlier text back,
added files are removed and deleted files are restored from the stored source history. Only the host reverts.

An accepted suggestion shows **Revert** in the thread's record, in Full review's footer and in
Activity's changes. The core decides (`proposal_revertibility`): it is enabled while every file still
holds what the suggestion wrote, and otherwise disabled with the core's reason as its tooltip
(“Can’t revert: {files} changed after this was applied”, “Can’t revert: the saved copy of the earlier
text is missing”, “Nothing to revert: no file was changed”, “Only the host can revert”, “Can’t revert yet: this change is
still being applied or needs recovery”). The answer is shared by every Revert of the suggestion and asked
again when its state changes or a file of its specification changes. A case-only rename reverts as a rename
back to the earlier spelling. Reverting
(`revert_proposal`) publishes the inverse as an accepted suggestion of the same discussion and the
original reads **Reverted** (`reverted_by` on the proposal summary, set when the summary is loaded);
reverting the revert makes the original current again. While an inverse waits for a decision (it could not
be accepted at once), Revert shows that inverse instead of publishing another. No time or person is shown for the revert.

Focused validation, from `desktop/`: `npx vitest run src/features/review src/features/agent
src/features/editing src/features/settings`; core: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib
-- review::revert`; real window: `node scripts/e2e/run.mjs review-added-deleted` (see
[the harness prerequisites](../../scripts/e2e/README.md)).

## Quitting the desktop app

The desktop app asks the core what is in flight before it quits, as the native app does (see [the quit warning](#agent-mode-selector-and-quit-warning)): the same warning lines, **Keep working** (the default) and **Stop sessions and quit** or **Quit anyway**. Confirming stops every agent (queues are paused, not cancelled), saves the window's drafts and answers, stops again for a message admitted meanwhile, then releases the data folder within the core's bound and quits. If draft text could not be saved, **Quit without saving** or **Keep working** is offered; if Codex has not confirmed it stopped, the app stays open; if the data folder could not be released, **Quit anyway** (quitting releases it) or **Keep working**. With nothing in flight the app quits at once.

- **What starts it.** **Quit Peer Spec** in the menu and Ctrl+Q (Cmd+Q on macOS) everywhere. On Windows and Linux, closing the main window (its close button or Alt+F4) quits through the same flow. While the window is still loading or shows a startup refusal screen, Ctrl+Q and the menu's Quit release the data folder and quit at once: nothing can be in flight yet.
- **Bounded exit.** Once the data folder is released, the app ends its process if the web engine has not finished closing within 5 s, and logs it (`desktop.exit`). Quitting while the launch's model discovery waits on Codex cancels it and ends the Codex process tree. On macOS, closing the window keeps the app running in the menu bar, as the native app does; the window comes back from the Dock icon or any menu command, with its selection and drafts.
- **Not part of it.** Closing a detached discussion window closes only that window. Signing out of or shutting down the OS ends the app without the flow (the web engine reports no session end); the core recovers interrupted work at the next launch. A detached window's drafts are saved by its own autosave (1 s after typing pauses) and when it closes, not by the quit flow.

Validate with `npm test` in `desktop/` (`quitFlow.test.ts`, `StartupGate.test.ts`), `cargo test -p peer-spec-desktop` (the shutdown commands, the release of the data folder, the exit deadline, capabilities and generated bindings) and `node scripts/e2e/run.mjs quit` (quitting a relaunched window while its discovery waits on a provider that does not answer); the warning dialogs have not been checked on screen.

## Recovery blockers

If a source change or a specification creation is interrupted and the core cannot settle it by itself, Peer Spec shows a persistent notice instead of failing silently. It never blocks the window.

- **Source change partly applied** appears at the top of the specification's reader with **Complete** (install the remaining files), **Revert** (swap the installed files back to their original content) and **Abandon (keep files)** (release the specification and touch no file, which can leave old and new content mixed). When Peer Spec cannot observe which files were installed, only **Abandon (keep files)** is offered.
- **Specification creation failed** appears in the project's overview, in the Add Specification sheet and as a caution symbol on the project row, with **Discard**, which removes the creation's private staging folder when it holds only the generated README and keeps any other file as found.
- **A Codex run could not be recovered** appears in the discussion's composer and **The editing queue could not be restored** on the specification. Neither offers an action: Peer Spec tries again at the next launch, and the queue stays paused until you resume it in Activity (**Show activity** opens it).

Every action asks for confirmation and explains what it does to the files. A refused action keeps its notice and shows the core's reason. Notices update from the core's recovery and catalog changes and disappear when the core settles the operation. Run `scripts/test-native-proposals.sh` for the wording and action checks and `scripts/test-native-projects.sh` for the project surfaces after building. The interruptions themselves are covered by the core's recovery tests (`./scripts/test-core.sh -p peer-spec-core recovery`); a mounted check of an interrupted operation on screen is not automated.

### Recovery blockers in the desktop app

The desktop app shows the same blockers from the core's `recovery_blockers`, re-read on recovery and catalog changes and after missed notices, never polled. Each failed record is isolated to its own place, so the window opens and every other specification keeps working:

- A specification's blockers sit in a bar above its document (or under its summary when no document is open), and its row in the sidebar shows a caution symbol that is also part of the row's spoken name.
- A project's failed creation sits under the project's summary, in the **Add specification** dialog, and as a caution symbol on the project row.
- A discussion's unrecovered run sits at the top of its composer, in every presentation.

Each blocker shows the core's diagnostic (which files were installed, moved aside or not installed) and buttons for exactly the actions the core offers. On Windows, where a file is replaced by moving the original into the specification's private staging folder and then installing the new file, an interruption between the two steps is a partly applied change: **Complete** installs the new file, **Revert** moves the original back, and **Abandon (keep files)** leaves the original in the staging folder, so the file can be missing from the specification. Each action opens a confirmation with what Peer Spec found and what the action does; Revert, Abandon and Discard start on **Cancel**. The confirmation stays until the core answers; a refusal keeps the blocker with the core's reason, and a blocker disappears only when the core no longer reports it.

Validate with `npm test` in `desktop/` (`recoveryModel.test.ts`) and `cargo test -p peer-spec-desktop` (the command list, capabilities and generated bindings); none of it has been checked on screen, and no interrupted operation has been resolved through the desktop app.

## Creation proposals from project discussions (core and host)

An Agent turn in a trusted, open project discussion can propose a new specification under a
configured discovery root. The provider returns a single-line title, a new folder name and
Markdown or supported configuration text files. Paths are relative to that folder; subfolders
such as `adrs/` are allowed. Limits are 2 MiB per file, 4 MiB total and 2,000 files, with at least
one Markdown file. Invalid output fails the run without publishing an answer or proposal.

The core retains exact object bytes and digest-verified evidence. Review reads source and rendered
Markdown, and previews the live destination with an optional folder override. Conflicts name the
folder and keep the proposed source readable. A revision must name the Pending version captured
by that turn; it supersedes that version atomically. Reject records a decision and keeps evidence.
Pending creations appear in Ready for review and in Agent work. **Creation is always reviewed**,
including when automatic edit approval is enabled: no project folder or file is written by a run.

Core/host APIs: `list_creation_proposals`, `read_creation_proposal`,
`preview_creation_proposal`, `reject_creation_proposal`, `create_specification_from_proposal`.

**Creation review in the desktop app (SPEC-014 T8).** Between a project discussion's transcript and
its composer, each proposal is a one-line card: the proposed title, its revision, file count and
state (Waiting for review, Replaced by a newer revision, Rejected, Created). **Review** (**Show**
for a decided one) opens the review: every proposed file listed as the document switcher groups
a specification (folders such as `adrs/` as sections), shown rendered (Read) or as exact text
(Source), the agent's rationale, and for a Pending proposal the destination: an editable folder
name under the discovery root, checked again by the core as you type (resolved path, parent
folders it would create, a conflict naming the folder) with Create specification available only
while the core's plan is current. **Reject** records the decision; nothing is written to the project
by viewing, previewing or rejecting, and no proposal is ever created automatically. **Create
specification** writes the folder and files, registers the specification and moves the discussion
into it; the window then selects the new specification at `requirements.md` (else its first
Markdown file) with the moved discussion selected first in its list, its card now Created. Errors
(a destination that appeared meanwhile, a failed write) stay in the review, and the plan is checked
again. Decided proposals stay read-only history.
Schema 16 preserves schema 15 data in one transaction; older builds refuse the upgraded store.
Focused Windows validation: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- review::creation
agent::output agent::capture creation storage conversations::summaries change_feed wire`, and
`pwsh scripts/test-core.ps1 -p peer-spec-core --test baseline_store --test agent_runs`.
On macOS run `./scripts/test-core.sh -p peer-spec-core review::creation`; native adoption is pending. The review in the desktop app: from `desktop/`, `npx vitest run src/features/review src/features/composer` (interface checks), and on screen `node scripts/e2e/run.mjs creation-review` (needs `pwsh scripts/run-desktop.ps1 -BuildOnly` first).

## Durable agent status in the desktop app

The title-bar button reads **3 need you · 3 running** and opens **Agent work** (all projects). The popover reads the durable inbox and bell. **NeedsInput** alone counts as "needs you" in the button, on Home, the bell and specification marks; the popover's **Needs you** section lists those questions together with the changes ready for review. Unread human comments do not count as agent replies. Pending review and unread agent replies survive reopening the same data directory. Attention disappears when its cause is resolved; **Mark replies read** acknowledges the displayed versions atomically, so a newer reply remains unread. Resolved discussions never appear. Nothing is dismissed just by opening the status popover.

In a discussion transcript your agent's work shows as plain text, never a box. While the turn runs, directly under the agent's name: **Cooking… 0:42 ›** ("Cooking…" shimmers slowly, still with Reduce Motion; the clock ticks live). Clicking it, or Enter or Space on it, opens the steps inline on a thin left hairline in small secondary text with the newest in the text colour and a verb column (Thought, Read, Searched, Ran, Edited, Used); they start folded and stay as left while the discussion is open. When the turn settles the line goes and the duration joins the name line's metadata (**Sonnet 5.5 · Low · 1m 12s ›**), which opens the same steps above the answer. The steps are only retained provider-reported reasoning summaries, reads, searches, commands, edits and tool calls, and update with run notices. The renderer makes the toggle itself (`aria-expanded`, keyboard reachable) and announces the running state once, not the ticking clock. The clock counts from the first reported step, so it appears with it. Duration is the span of reported step observation times, since the core has no turn timestamps. Missing capture, duration and step completion stay explicit. Remote replies have no local work evidence. Replies carry their owner's initials and a stable colour; threads with several people also say **for <name>** (the local person is **you**).

Streaming work evidence is saved about every 250 ms, and immediately on reported step completion
and turn teardown, before the terminal outcome. A transcript reads all its local runs in one
`conversation_work_steps` batch and follows conversation/run notices. Focused regression checks:
`pwsh scripts/test-core.ps1 -p peer-spec-core work_steps --lib` and
`pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`.

Questions use vertical numbered choices, Previous / Next and a free-text field when the provider permits one. Number keys choose options while focus is outside the answer field. Home, Agent work and the thread share saved answers. `@agent` switches Comment to Ask and always addresses the sender's own agent. Ask and Edit need no mention; Home and project-page messages always address the agent.

**One session** is available as a specification mode and as the default for new specifications in Settings › Agent › Edits; the panel's ⋯ menu changes one specification's mode (a change waits for running work). It preserves the core's `SingleWorker` value. Ask and Edit queue in one worker context and their replies return to their origin discussions. Pending requests say **In session · 2nd in line** and the composer shows **One session · 2nd in line** beside Send, using the core's session position (which includes the active request). Removal remains available until dispatch; Stop targets only the current run. A strip above the discussion list shows the session's current request, queue length, the shared session's context pie (see [Context usage and account limits](#context-usage-and-account-limits-core-and-host)) and a ⋯ menu with the requests in line, **Context for next request** (compact or start fresh) and the agent mode (SPEC-015 REQ-099.4).

Focused Windows validation: `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::inbox:: --lib`, `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::marks:: --lib`, `pwsh scripts/test-core.ps1 -p peer-spec-core conversations::summaries::bell_tests:: --lib`; bindings: `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings --lib`. In `desktop/`: `npm run typecheck`, `npm run lint`, `npx vitest run`. Real-window scenarios: `node scripts/e2e/run.mjs creation-review one-session project-discussions` after a desktop build and the fake-codex build. These scenarios were written but not run for this increment.

The selected specification's mode is also in the Discussions panel's ⋯ menu, and Settings › Agent › Edits holds the defaults. Queue/history details are available through **Edit history…**. No new dependency or schema upgrade is needed. Swift retains its previous controls until the native follow-up in [mac-session §31](../../.specs/SPEC-008-tauri-desktop/mac-session.md#31-2026-10-08-durable-bell-and-one-agent-status-spec-014-t3-direction-c).

Focused Windows checks: the session's `core-test-a.ps1 -p peer-spec-core --lib conversations::`, `core-test-a.ps1 -p peer-spec-core --lib change_feed`, `core-test-a.ps1 -p peer-spec-core --lib wire`; `desktop-cargo-a.ps1 test -p peer-spec-desktop --lib` and `desktop-cargo-a.ps1 check -p peer-spec-ffi`; in desktop, `npm run typecheck`, `npm run lint`, `npx vitest run src/features/agent src/features/editing src/features/home src/app`. On screen: `node scripts/e2e/run.mjs toolbar` shows the idle item and empty popover; rows and restart persistence not seen.

## Context usage and account limits (core and host)

SPEC-012 Increment 1 gives the core and the desktop host read-only context usage and account limits; the desktop app shows them as the context pie, its popover and the Usage limits section of Settings › Agent (below).

- **Context usage.** `context_usage` reads a discussion's agent context: its own, or in One session the specification's shared worker context. The figure is the last usage a run of that context reported: Codex's `thread/tokenUsage/updated` (exact), or Claude Code's last main-conversation request against the window its result reports for the model (approximate). An unknown window, a provider that does not report, no run yet, a reset context and an unreadable report each stay explicit; nothing reads as zero. The figure survives restart in the run's record (no schema change); Start new agent context makes it disappear. Reading starts nothing.
- **Account limits.** `provider_limits` returns the limits held in memory (none after a restart). `refresh_provider_limits` reads Codex's limits once: it checks the sign-in type first (an API key or Amazon Bedrock has no subscription limits, signed out says so), then reads the limit buckets, and never starts a thread or turn. Opening a usage view reuses a read made within the last minute; an explicit Refresh reads again; a refresh that is already running is joined, not repeated. A failed refresh keeps the last good figures marked stale with the reason; saving a provider's settings marks them stale too, and the next opened view reads again. Codex's limit updates during a turn and Claude Code's limit events in your own runs update the held figures; Claude Code limits are never read separately. The sign-in e-mail, tokens and raw account responses are never kept or logged. Compact now is reported as not yet supported for every provider.
- **Notices.** `ProviderLimitsChanged { provider }` announces a started or settled refresh and merged updates; a recorded context figure arrives as the run's `RunChanged`.

**Desktop app (SPEC-012 T10 to T12, SPEC-015 REQ-095).** A small pie beside the model chip of every agent composer of an existing discussion shows how full its agent context is (Home's and the project page's start composers have none: no discussion exists yet). In One session the strip above the discussion list shows the pie of the shared session instead. An unknown figure is an empty outline with the reason in its tooltip, never a zero fill; a figure above the window is drawn full in the warning colour with its number kept; Claude Code's fill is approximate (dashed rim, "About 24%"). Selecting the pie opens a card with the used share and bar, "65k of 272k tokens", the model and report time, and the account limits of the context's provider (else the discussion's selected model): per bucket and window the share, a bar, the reset in words and as a local time, the plan, and when they were read. A stale read keeps its last good figures marked "Stale" with the reason; a failed refresh shows its reason beside them. Claude Code's limits show each bucket "as of" the time a run reported it, unreported shares as "Unavailable", and Refresh limits is disabled with the reason (the core refuses it). Opening the card, or the Usage limits section of Settings › Agent, refreshes the limits once with `Opened` (the core reuses a read within a minute and joins a running one); **Refresh limits** reads again with `Requested`; closing the card or leaving Settings cancels a refresh still running. Rendering the pie never refreshes anything, and a provider that is off in Settings is listed as off and not started. The pie follows the discussion's runs through the change feed (`RunChanged`) and the limits follow `ProviderLimitsChanged`.

Real-provider figures are pending the user's own runs (SPEC-012 T13). Focused validation (Windows): `pwsh scripts/test-core.ps1 -p peer-spec-core -- agent::limits agent::usage agent::providers wire::` and `pwsh scripts/test-core.ps1 -p peer-spec-desktop bindings`; from `desktop/`, `npm run typecheck`, `npx vitest run src/features/usage src/features/discussions src/app/entityCache.test.ts` and `npx eslint src/features/usage src/features/settings`; in the real window `node scripts/e2e/run.mjs usage discussions-panel one-session settings-page comment-anywhere` (needs the fake-codex binary: `pwsh scripts/test-core.ps1 -p peer-spec-core provider_cache`).

Failed-request cancellation regressions: `./scripts/test-core.sh -p peer-spec-core scheduling_cancel_settled_request` checks version conflicts, retained history, one-item scope, paused admission and unfulfilled prerequisites without a model call. In `desktop/`, run `npm test -- src/features/editing/editingModel.test.ts src/features/editing/editingStore.test.ts src/features/editing/PendingRequests.test.ts` for the distinct cancellation/continuation commands, labels and busy states.


### Work display and failure guidance in the desktop app

The active run’s status stays at the top while its work evidence scrolls. Reasoning summaries
appear as paragraphs in the reported order alongside commands and other activity. Long command
labels wrap to the pane’s width. Each command’s retained response metadata (the command and its
reported exit status) opens separately under **Command details**; raw command output is not retained.
The information icon shows the model and weakest containment label in a hover or keyboard-focus
tooltip, without expanding the composer. The tooltip retains that run’s own policy/probe versions,
property matrix, integration states and residual-risk explanations.

Failed turns keep their reason in the failed state of the transcript's work line and offer **Retry**,
**Open settings** and **Dismiss** (the renderer posts `runFailureAction`; a worker run's line in Activity
offers **Open settings** only). Codex authentication, usage or rate
limits, full context, sandbox and connection errors have specific guidance when Codex reports a
recognized structured error category or HTTP status. Unknown errors keep an explicit failure;
provider messages and additional details are never copied into diagnostics, and the app never
retries a turn automatically. Retrying errors remain under Codex’s own control; draft refinement
uses the same guidance and keeps the original draft.

Focused checks from `desktop/`: `npx vitest run src/features/agent/AgentRunArea.test.ts
src/features/agent/WorkLine.test.ts src/features/agent/workLineModel.test.ts
src/features/discussions/useTranscriptFailure.test.ts
src/features/discussions/transcriptMarkup.test.ts
src/features/reader/workToggle.test.ts`.
Core: `CARGO_BIN="$(command -v cargo)" ./scripts/test-core.sh -p peer-spec-core
codex_error_guidance --lib`. Real-window scrolling, wrapping and tooltip placement must also be
checked in the rebuilt Tauri app.
