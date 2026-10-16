# Settings and storage

Native Settings → Diagnostics offers **Export diagnostics…**. The core writes a local redacted
JSON bundle of versions, settings and application logs, without specification, discussion, draft,
prompt or credential text. Exporting starts no provider and uploads nothing. **Reveal in Finder**
checks the exported path with the core before opening Finder. The separate Debug diagnostics switch
controls opt-in traces for future agent runs.

Focused native validation: `./scripts/test-native-adaptation.sh` (explicit export, host facts,
checked receipt and no provider run).

Appearance, the Settings window (macOS) and page (desktop), per-discussion choices and storage maintenance.

## Appearance

View → Appearance offers System, Light and Dark across native and rendered surfaces.

## Settings window and inline chat defaults (macOS)

Native Settings → **Providers** independently enables Codex and Claude Code, saves an optional
absolute native executable path, and shows the core's checked version and installation state.
**Choose…** uses the macOS file panel; **Save path** persists only that provider. An empty path
uses core detection. **Check providers** refreshes metadata for enabled providers without starting
a model turn. Disabled providers retain their saved model choices and start no discovery process.
Codex is enabled by default and Claude Code is disabled by default.

All native model pickers retain the provider and model pair, including discussion preferences,
default choices, diagram repair and single-worker overrides. Claude-only defaults can be saved
while Codex is disabled. Prompt refinement currently offers Codex models because the core does
not support Claude refinement. Existing unavailable selections remain explicit.

Focused validation: `./scripts/test-native-conversations.sh --provider-settings-only` verifies
Claude-only defaults, session persistence, provider ID collisions, disabled-provider behavior and
rejected executable paths without model calls.

Peer Spec → Settings (⌘,) groups Appearance, Inline chat, Capabilities, Prompts and Diagnostics in one native window. The reader toolbar has no settings button; its document controls align to the right. Inline Chat saves defaults in `inline-chat-defaults.json`. Each discussion autosaves its own Comment/Ask/Agent mode, model and reasoning effort and restores them across navigation and app restarts. Changing one discussion does not change another or overwrite the defaults. New discussions inherit the last selected Comment/Ask/Agent mode in the current window, initially Comment, and use the model/effort defaults. Existing discussions retain their own selections. Empty unposted composers remain transient. Quit waits for pending choice saves and reports failures. A discussion's model and effort are its own choice; Settings supplies the defaults and a Single worker specification's worker model and effort apply when the worker job is dispatched, so Send is not disabled by an unavailable worker model.

## Immediate settings saves

Windows settings replacement retries transient sharing violations within a bounded delay. If another program keeps the settings file open without delete sharing, saving returns a conflict, retains the previous contents and removes the staged file; close the other program's handle and retry. Focused core check: `./scripts/test-core.sh -p peer-spec-core storage::settings` on macOS, or the Windows MSVC/SQLite test command in `AGENTS.md` with the same filter.

Settings save independent choices immediately: appearance, discussion tab layout, provider capabilities, diagnostics and automatic approval. Related model/reasoning choices, worker defaults and prompt editors use **Save**. Settings labels align left; compact, equal-width menus align on the right in Settings, worker configuration and the prompt refiner. Worker drafts remain intact while switching settings pages. Changing a specification's agent mode in Settings → Agent edits saves one selection and applies it immediately when idle, or after existing work and review finish. It does not require restarting. Queues restore paused after an app launch and require explicit Resume. Run `scripts/test-native-proposals.sh --settings-feedback-only` for settings persistence and layout checks, and `--editing-coordination-only` for the mounted Activity and pending mode controls.

## Desktop Settings page

Desktop dropdown menus stay next to their trigger and within the window, including menus inside contained panels and dialogs. Long reasoning choices wrap onto another row rather than extending past the edge. Focused regression check: in `desktop/`, run `npm test -- src/components/MenuButton.test.ts src/features/composer/ComposerOptions.test.ts`; verify the project and model menus on Home in a narrow window.

The Tauri app also runs on macOS through the local development build. Its (i) explanations appear above Settings and modal dialogs, without clipping to their containers. Hover or click opens an explanation; Escape dismisses it before leaving Settings or closing a dialog. Focused regression checks: in `desktop/`, run `npm test -- src/components/InfoButton.test.ts`; verify Settings → General → Collaboration and Add project → project trust in the rebuilt app.

The desktop app opens Settings (Ctrl+, or Cmd+, on macOS, the app menu, the command palette or the navigator footer's gear) as a full-window page above the workspace: its own title bar with **Back** (Esc), the title and the window buttons, a section list with a search field, and the chosen section. The workspace stays loaded underneath and returns as it was. Search lists the sections whose title or settings match and hides the rows that do not; Esc clears the search first, then leaves Settings. Sections: **General**, **Agent**, **Prompts**, **Storage and diagnostics** and **About**. Every page is a list of sections, each a heading, one muted line saying what it holds and its rows or tables; longer explanations sit behind an (i) popover. The navigator's footer holds the branch (with the local-changes dot), right after it a **Settings** gear on every desktop platform. The gear opens the full Settings page; theme choices remain in General › Theme. It is a quiet borderless button that shows a soft fill only on hover. Choice controls save when changed, show "Saved" beside the row, and on a failure show the stored value again with the error and **Retry**. Text drafts use a footer with **Revert** and **Save**; the page keeps its draft while you switch sections, and leaving Settings with unsaved text asks to Save, Discard or Cancel. A setting saved in one window refreshes the same section in other windows (a draft you are editing stays). Per-specification options are not here: a specification's agent mode, Edit history and its own Auto-accept edits are in the Discussions panel's ⋯ menu.

- **General.** Theme (System, Light or Dark in a segmented control); **Reading** (font, size 12 to 22 px with 15 as the default, line width narrow, medium, wide or **Full width** (no maximum; the choice is saved as `full` in `presentation.json`, which builds older than this one cannot read), and line spacing compact or comfortable, with a live preview); Collaboration. Reading applies at once to the open documents and to discussion messages, and is saved in `presentation.json`. Wide allows 100 characters per line. **Custom** accepts a whole percentage from 30 to 100 of the available reading area; it also controls the width of an expanded discussion. Selecting a preset clears the custom percentage. The optional `reader_width_percent` field preserves existing preferences without a database migration; an older build can ignore it and may discard it when saving.
- **Agent.** The provider (the only place the interface names it), **Default models** (a table of Discussions, Prompt refiner and Diagram repair with their model and reasoning), **Models**, **Edits** and **Safety**. Prompt refiner and Diagram repair offer **Same as Discussions** first: each new action follows the app's current Discussions model and reasoning. An explicit selection stays independent. **Models** is a table in the style of an editor's language-model list: a search field, then one row per provider model with a show toggle (an eye, crossed out while the model is hidden), its name and its reasoning levels as chips (a shown level is filled, a hidden one muted). The provider reports no context size, so the table has no such column. Every toggle saves at once; the last shown model and the last shown level of each shown model cannot be turned off, and those toggles are drawn disabled with the reason in a tooltip (a hidden model's levels say to show the model first); a toggle stays focused while its change saves. Hidden choices disappear from all desktop model pickers, including the default rows. A default whose model or level you hide moves to the first shown model and its first shown level; inheritance remains inheritance. A picker with one model and one level reads as plain text such as "Astra · Low"; the provider's `xhigh` level reads "Very high" everywhere. The choice is stored in `model-visibility.json`. If no shown model is reported, the pickers stay empty and Models offers available models to restore a choice. **Edits** has **Auto-accept agent changes** (the app default), **Conflict handling** and **Default for new specifications** (At the same time, One at a time or One session); each saves at once, reading the saved defaults and changing one field. **Safety** holds the MCP, plugin and skill switches, web search and the protection check. **Other people** holds **Let others talk to my agent** (Ask me each time, the default, or Without asking), which decides whether another person's request for your agent in a shared discussion waits for your Approve or runs on arrival; a person's card (click their avatar in a discussion's participants) can override it for that person ("Talk to my agent without asking"), in every specification. Both are stored in the database; a store upgraded by this build cannot be opened by older builds.
- **Prompts.** Comment prompts edit the wording of the three templates, labelled **/ask messages**, **Messages to your agent** and **Steer**, in a monospace editor. **Restore all defaults** replaces the draft only; Save writes `prompts.json`. **Preview sample** renders the current template with a sample comment through the core, so it shows the same errors a save would. The prompt refiner's instructions use the same `$` skill editor as the composers (personal skills only; Enter adds a line). The model preference is chosen on the Agent section; instructions can be saved while following Discussions. Both load and save without Codex. If Discussions itself has no default, an inherited action still requires model setup before it can run.

Validate with `pwsh scripts/test-core.ps1 -p peer-spec-core renderer_protocol` (the reading presentation the renderer receives), in `desktop/` `npm run typecheck`, `npm run lint` and `npx vitest run`, and on the real window `node scripts/e2e/run.mjs settings settings-page`.

Settings suspends workspace commands while keeping Quit available; Back restores the mounted
workspace and its focus. On Windows the Settings title bar holds Back, the title and the window
buttons. Form controls share a 240 px column. Model visibility cannot hide the last supported
reasoning level of a shown model. A composer with one model and one level shows a noninteractive
text label; hidden saved choices are not offered again in its menu. Focused frontend checks:
`npx vitest run src/features/settings src/features/composer/ComposerOptions.test.ts src/app/appCommands.test.ts`.

A search with no matches preserves unsaved Settings drafts. If Save fails while closing, Settings
clears the search and shows the page whose draft failed. A discussion with a hidden saved reasoning
level can choose the remaining shown level from its model menu, even when there is only one.

Existing global reasoning visibility upgrades to independent lists, intersecting the old set with
each model's supported levels and retaining its first supported level when that intersection is
empty. A restricted legacy file waits for provider metadata; it is left intact if metadata is
unavailable. Existing explicit refiner and diagram choices remain explicit; an unset refiner or
missing diagram default follows Discussions. The core upgrades these strict preference files
atomically; older builds cannot read the upgraded files. There is no database schema change.

Model toggles retain saved shown models that discovery temporarily omits. An unavailable saved
default stays explicit unless its model or level is hidden; the picker marks it unavailable.
When metadata arrives or supported levels change, the core repairs affected defaults even if
the visibility file itself needs no change. A provider model reporting no reasoning levels is
an actionable error, and a failed picker refresh clears the previous choices. In Settings,
each selected model or reasoning control with one choice becomes text; an unset Discussions
default retains its setup picker, and auxiliary rows retain Same as Discussions.

The prompt refiner captures instructions, the effective model and provider switches together
at admission. An explicit refiner or a configured Discussions default can run without a separate
provider-wide model default. Disabled providers and unsupported refinement providers are refused
before execution; unknown models and unsupported efforts are checked before the provider thread starts.

Focused model-contract checks: `pwsh scripts/test-core.ps1 -p peer-spec-core preferences::model_visibility --lib`
and `pwsh scripts/test-core.ps1 -p peer-spec-core agent::refinement --lib`; in `desktop/`,
`npx vitest run src/features/settings src/features/composer src/ipc/prompts.test.ts`.

## Diagnostics export and application log

Peer Spec sends no telemetry and no crash reports. Settings → Storage and diagnostics has **Export diagnostics…** (desktop app) to write one file you can attach to a report. The button shows a busy state, then the file's path and **Show in folder**; a failure keeps its text with **Retry**. The bundle is `<data directory>/diagnostics/peer-spec-diagnostics-<UTC time>.json` and holds:

- **Versions:** application, interface and core versions, the database schema and containment policy versions, the operating system, the web engine with its pinned Chromium and CEF versions and the renderer sandbox state (on Windows the CEF runtime runs without Chromium's renderer sandbox). The Codex version is listed as not recorded, because reading it would start Codex.
- **Settings without secrets:** an explicit field list (appearance and sorting, provider switches, default agent and model choices, whether prompt templates and refinement instructions are customised, agent edit defaults). Prompt and instruction text is never included. A settings file that cannot be read is named by error code.
- **Logs:** the application log and, when you turned on Debug diagnostics, the newest provider startup traces, all redacted.

Never included: specification, discussion, draft and message text, or credentials. Exporting reads settings files and logs and writes one file; it starts no agent or provider and makes no network request. Redaction replaces your home folder with `~` and removes bearer, API-key, token and password values; review the file before you share it. Bundles stay until you delete them.

The core keeps one application log at `<data directory>/logs/peer-spec.log` (and one previous file, `peer-spec.log.1`), rotated at 1 MiB. It records runtime warnings and errors from the core and the desktop host as single redacted lines with codes, identifiers and error kinds, never document or discussion text. Clear temporary files does not remove it.

Validate with `./scripts/test-core.sh -p peer-spec-core diagnostics` (redaction, rotation, bundle contents and the absence of seeded specification, discussion and prompt text), `cargo test -p peer-spec-desktop` and, in `desktop/`, `npm test`.

## Network activity

Settings → About states what Peer Spec does and does not send. Peer Spec sends no telemetry or crash reports and makes no update checks: there is no updater, and you update by installing a newer release over the existing one (your data directory is kept). Its own network use is limited to the Git network operations you run. Two kinds of traffic come from components it does not control, and About discloses both:

- **Agent provider.** Codex contacts its model provider (OpenAI unless your Codex configuration says otherwise) only while an agent turn you started is running. The tools and integrations Codex uses, such as web search, MCP servers and plugins, may make their own requests under your Codex configuration.
- **Web engine.** On Windows and Linux, Peer Spec ships Chromium (CEF) and starts it with its background network services off: the component updater, Safe Browsing updates, Chrome Sync, domain-reliability and hyperlink-audit pings, metrics reporting, and the services for translation, Cast discovery, optimisation hints, form-field classification, Privacy Sandbox and network time. The engine therefore makes no connections of its own while the application is idle. Spell checking stays on and may download a dictionary the first time it checks a language the system does not provide. On macOS the system WebKit is the engine, and the operating system may make its own background requests, such as certificate checks. Documents are shown from local origins with a content security policy that allows no remote loads.

Validate that the idle app opens no off-machine connection with `pwsh scripts/check-idle-network.ps1 -Executable <path to peer-spec-desktop.exe>` on Windows: it starts the app with a disposable data directory, leaves it alone for 120 seconds (`-IdleSeconds 600` for the ten minutes of SCN-233), samples the TCP connections and UDP endpoints of the app and its Chromium child processes, and fails on any non-loopback connection, listener or UDP endpoint. Close a running Peer Spec first, because the app is single-instance. Equivalents for Linux (`ss -tunp`) and macOS (`lsof -i`) are not written yet. `cargo test -p peer-spec-desktop` covers the switch list's spelling only; the script is the check of the behavior.

## Error notices

Errors use consistent nonmodal notices with selectable text, a muted accent and an accessible severity icon in light and dark appearances. Forms keep feedback beside their controls; application and external-opening failures use a dismissible workbench banner. Long banner messages scroll without displacing the reader, and drafts and recovery actions remain available. Warnings and informational diagnostics have distinct accents; diagram errors retain their source and repair action. Every core failure carries a stable code, and one presenter chooses its severity and wording by that code, never by its message text; the core's own message stays as detail. A busy core shows a calm "try again" notice, Git failures say whether to check the network connection, credentials, a conflict or an interruption, and a cancelled operation you stopped is not shown as an error. Run `scripts/test-native-errors.sh` after building for focused native error presentation checks.

## Data directory

Peer Spec chooses its data directory in this order: the `--data-directory` argument (an absolute path, for disposable or isolated state), the `PEERSPEC_HOME` environment variable, then `~/.peerspec`. The core resolves the choice; it creates the directory readable only by its owner, keeps settings files owner-only, and never falls back to another directory if the chosen one cannot be used.

- **Closing releases the folder.** Quit and Restart close the data folder before the process ends (see the quit warning in [agent and proposals](agent-and-proposals.md#agent-mode-selector-and-quit-warning)), so a relaunch opens it on the first attempt. A closed Peer Spec refuses further requests with a message to restart.
- **One application at a time.** Only one Peer Spec application, whatever its interface, can use a data directory. A second one opens a startup screen naming the holder (its interface, process ID and start time) and offers **Retry** and **Quit**. It starts no recovery, scans or providers.
- **Refused locations.** Network shares are refused with an explanation naming the path. A folder that is not writable is refused the same way, with **Retry**.
- **Synced folders.** A data directory inside OneDrive, iCloud Drive or another synced folder is accepted. Avoid it if you can: the sync service can create conflicting copies of the database while Peer Spec uses it. The default data directory is not in a synced folder. Copied data folders and rclone mounts are not supported.
- **Start fresh.** A store created before the schema 11 baseline cannot be opened and is left unmodified. **Start fresh…** asks for confirmation, then renames the directory to a dated archive beside it (`<name>-archived-<UTC date and time>`) and creates a new store. Nothing is deleted and specification files are unaffected. A dismissible notice names the archive so you can delete it yourself; Peer Spec never does.
- **Not a data folder.** A folder that contains other files and no Peer Spec data is refused without Start fresh. Its files and permissions are left as they are; choose an empty folder or an existing data folder instead.
- **Newer version.** A store created by a newer Peer Spec is refused unmodified, with no suggestion to delete it. Open it with that version or a later one.
- **Other refusals.** A SQLite library that differs from the reviewed one is refused naming the difference.

Validate with `./scripts/test-core.sh -p peer-spec-core --test baseline_store` and `./scripts/test-core.sh -p peer-spec-core storage::` for the core rules, and `scripts/test-native-storage.sh` after building the app for the native checks that open the store through the app. The refusal screens are not covered by an automated native test; check them manually: launch twice on one `--data-directory`, and once on a store from an older build.

## Allow Claude Code to run commands (desktop)

Settings → Agent → Safety has **Allow Claude Code to run commands**, on by default on every platform
(`save_claude_code_commands`, the `[provider.claude] commands` setting). With it off, Claude Code can
only edit files in the agent's copy of the specification. It applies from the next Claude Code turn,
with no notice in the composer. Where the core reports no command sandbox (Windows) the row carries
a **Not sandboxed** tag while it is on and its (i) popover says commands are not sandboxed on this
computer and can change files outside the specification copy; where the sandbox exists (macOS) the
popover says commands can write only in the copy and to temporary folders. Codex has no such switch.
Focused validation, from `desktop/`: `npx vitest run src/features/settings`.

## Storage

Settings → **Storage** shows space used by agent run files, **agent workspaces** (the private copies of a specification that agent contexts edit; maintenance removes those of closed contexts and the oldest idle ones beyond their budget), provider temporary files, saved source/images, discussions/history, Git worktrees and settings. **Clear temporary files…** asks for confirmation, removes finished-run working copies/scratch/debug logs and idle discovery/refinement files, and skips active work. It also removes saved source copies that no discussion anchor, proposal, source change or active agent request uses once they are more than a day old, then compacts the local database. Reading documents and images never saves copies; only anchors, proposals, source changes and agent captures do. Saved-copy removal waits while a source change or agent capture is in progress. Discussions, answers, drafts, saved run metadata, pending proposals and source history remain available after restart; new agent turns create fresh working files and retain their existing context. Removed input copies and diagnostics cannot be inspected afterward. Specification source, Git worktrees and provider-owned history outside the selected app data directory are retained. Sizes are summed file lengths, so actual freed disk space can differ. **Cancel** beside the progress indicator stops a running measurement or cleanup; files already removed stay removed. Validate with `scripts/test-core.sh -p peer-spec-core --lib storage_maintenance` and `scripts/test-native-storage.sh` after building the app.
